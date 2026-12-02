// SPDX-License-Identifier: GPL-3.0-or-later

//! Safe select-and-paste orchestration: set -> ack -> hide -> verify focus -> paste.

use std::path::Path;
use std::time::{Duration, Instant};

use clipd_core::{Config, ItemKind, StoreReader};
use gio::Application;
use log::{debug, warn};

use crate::backend::{Backend, BackendError, ClipContent, PasteOutcome, Target, TargetId};
use crate::ingest::WriterHandle;
use crate::notify::{notify_copied, notify_message};
use crate::terminal_match::pick_paste_key;

const FOCUS_TIMEOUT: Duration = Duration::from_millis(300);
const FOCUS_POLL_INTERVAL: Duration = Duration::from_millis(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteStep {
    Done,
    NotifyCopied,
}

/// Pure decision function for post-paste outcome handling.
pub fn decide_paste_step(
    has_target: bool,
    focus_ok: bool,
    outcome: Result<PasteOutcome, &BackendError>,
) -> PasteStep {
    if !has_target || !focus_ok {
        return PasteStep::NotifyCopied;
    }
    match outcome {
        Ok(PasteOutcome::Done) => PasteStep::Done,
        Ok(PasteOutcome::TargetMismatch | PasteOutcome::Unsupported) | Err(_) => {
            PasteStep::NotifyCopied
        }
    }
}

/// Load full payload, set clipboard with ack, verify target focus, and paste.
#[allow(clippy::too_many_arguments)]
pub async fn select_and_paste(
    app: &Application,
    backend: &Backend,
    reader: &StoreReader,
    writer: &WriterHandle,
    config: &Config,
    data_dir: &Path,
    item_id: i64,
    target: Option<Target>,
    paste_requested: bool,
    is_popup_active: impl Fn() -> bool,
) {
    let t0 = Instant::now();
    let Ok(Some(detail)) = reader.load_full(item_id) else {
        warn!("selected item {item_id} no longer exists");
        return;
    };

    let content = match detail.summary.kind {
        ItemKind::Text => {
            let Some(text) = detail.text else {
                return;
            };
            ClipContent::Text(text)
        }
        ItemKind::Image => {
            let Some(rel) = detail.img_path else {
                return;
            };
            let full_path = data_dir.join(rel);
            let (tx, rx) = async_channel::bounded(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(std::fs::read(&full_path));
            });
            match rx.recv().await {
                Ok(Ok(png)) => ClipContent::Image { png },
                Ok(Err(err)) => {
                    warn!("failed to read stored image: {err}");
                    notify_message(app, "clipd", "Không copy được");
                    return;
                }
                Err(_) => {
                    notify_message(app, "clipd", "Không copy được");
                    return;
                }
            }
        }
    };

    if let Err(err) = backend.set(content).await {
        warn!("failed to set clipboard content: {err}");
        notify_message(app, "clipd", "Không copy được");
        return;
    }
    let t_set = t0.elapsed();

    writer.touch(item_id);

    if !paste_requested {
        debug!("copy-only completed in {t_set:?}");
        return;
    }

    let Some(target) = target else {
        // On KDE Wayland (no foreign-toplevel), wait until popup loses focus before portal paste.
        if matches!(backend, Backend::DataCtl(_)) {
            if !wait_popup_inactive(&is_popup_active, FOCUS_TIMEOUT).await {
                notify_copied(app);
                return;
            }
            let fallback_target = Target {
                id: TargetId::WaylandToplevel(0),
                app: Default::default(),
            };
            let key = pick_paste_key(&fallback_target.app, config);
            let res = backend.paste(&fallback_target, key).await;
            if decide_paste_step(true, true, res.as_ref().map(|v| *v)) == PasteStep::NotifyCopied {
                notify_copied(app);
            }
            return;
        }
        warn!("auto-paste skipped: no target window was captured when the popup opened");
        notify_copied(app);
        return;
    };

    // GNOME extension PasteInto activates and pastes atomically inside Mutter.
    let skip_focus_wait = matches!(target.id, TargetId::MetaWindow(_));
    let focus_ok = if skip_focus_wait {
        true
    } else {
        wait_focus_on(backend, &target, FOCUS_TIMEOUT).await
    };

    if !focus_ok {
        debug!("focus did not return to target within {FOCUS_TIMEOUT:?}; falling back to copy");
        notify_copied(app);
        return;
    }

    let key = pick_paste_key(&target.app, config);
    debug!("pasting into {target:?} with {key:?}");
    let outcome = backend.paste(&target, key).await;
    match decide_paste_step(true, focus_ok, outcome.as_ref().map(|v| *v)) {
        PasteStep::Done => {
            debug!(
                "select_and_paste completed in {:?} (set={t_set:?}, key={key:?})",
                t0.elapsed()
            );
        }
        PasteStep::NotifyCopied => {
            match &outcome {
                Err(err) => warn!("paste failed: {err}"),
                Ok(other) => warn!("auto-paste fell back to copy-only: {other:?}"),
            }
            notify_copied(app);
        }
    }
}

async fn wait_focus_on(backend: &Backend, target: &Target, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if backend.is_focused(target).await {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        glib::timeout_future(FOCUS_POLL_INTERVAL).await;
    }
}

async fn wait_popup_inactive(is_popup_active: &impl Fn() -> bool, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if !is_popup_active() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        glib::timeout_future(FOCUS_POLL_INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decides_paste_step_across_all_branches() {
        assert_eq!(
            decide_paste_step(false, true, Ok(PasteOutcome::Done)),
            PasteStep::NotifyCopied
        );
        assert_eq!(
            decide_paste_step(true, false, Ok(PasteOutcome::Done)),
            PasteStep::NotifyCopied
        );
        assert_eq!(
            decide_paste_step(true, true, Ok(PasteOutcome::TargetMismatch)),
            PasteStep::NotifyCopied
        );
        assert_eq!(
            decide_paste_step(true, true, Ok(PasteOutcome::Unsupported)),
            PasteStep::NotifyCopied
        );
        let err = BackendError::Timeout;
        assert_eq!(
            decide_paste_step(true, true, Err(&err)),
            PasteStep::NotifyCopied
        );
        assert_eq!(
            decide_paste_step(true, true, Ok(PasteOutcome::Done)),
            PasteStep::Done
        );
    }
}
