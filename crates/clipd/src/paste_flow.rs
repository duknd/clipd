// SPDX-License-Identifier: GPL-3.0-or-later

//! Safe select-and-paste orchestration: set -> ack -> hide -> verify focus -> paste.

use std::path::Path;
use std::time::{Duration, Instant};

use clipd_core::{Config, ItemKind, ItemSummary, StoreReader};
use gio::Application;
use log::{debug, warn};

use crate::backend::{Backend, ClipContent, PasteOutcome, Target, TargetId};
use crate::ingest::WriterHandle;
use crate::notify::notify_copied;
use crate::terminal_match::pick_paste_key;

const FOCUS_TIMEOUT: Duration = Duration::from_millis(300);
const FOCUS_POLL_INTERVAL: Duration = Duration::from_millis(15);

/// Load full payload, set clipboard with ack, hide popup, verify target focus, and paste.
#[allow(clippy::too_many_arguments)]
pub async fn select_and_paste(
    app: &Application,
    backend: &Backend,
    reader: &StoreReader,
    writer: &WriterHandle,
    config: &Config,
    data_dir: &Path,
    summary: ItemSummary,
    target: Option<Target>,
    paste_requested: bool,
    hide_popup: impl FnOnce(),
) {
    let t0 = Instant::now();
    let Ok(Some(detail)) = reader.load_full(summary.id) else {
        warn!("selected item {} no longer exists", summary.id);
        hide_popup();
        return;
    };

    let content = match detail.summary.kind {
        ItemKind::Text => {
            let Some(text) = detail.text else {
                hide_popup();
                return;
            };
            ClipContent::Text(text)
        }
        ItemKind::Image => {
            let Some(rel) = detail.img_path else {
                hide_popup();
                return;
            };
            match std::fs::read(data_dir.join(rel)) {
                Ok(png) => ClipContent::Image { png },
                Err(err) => {
                    warn!("failed to read stored image: {err}");
                    hide_popup();
                    return;
                }
            }
        }
    };

    if let Err(err) = backend.set(content).await {
        warn!("failed to set clipboard content: {err}");
        hide_popup();
        return;
    }
    let t_set = t0.elapsed();

    writer.touch(summary.id);
    hide_popup();

    if !paste_requested {
        debug!("copy-only completed in {t_set:?}");
        return;
    }

    let Some(target) = target else {
        notify_copied(app);
        return;
    };

    // GNOME extension PasteInto activates and pastes atomically inside Mutter
    let skip_focus_wait = matches!(target.id, TargetId::MetaWindow(_));
    if !skip_focus_wait && !wait_focus_on(backend, &target, FOCUS_TIMEOUT).await {
        debug!("focus did not return to target within {FOCUS_TIMEOUT:?}; falling back to copy");
        notify_copied(app);
        return;
    }

    let key = pick_paste_key(&target.app, config);
    match backend.paste(&target, key).await {
        Ok(PasteOutcome::Done) => {
            debug!(
                "select_and_paste completed in {:?} (set={t_set:?}, key={key:?})",
                t0.elapsed()
            );
        }
        Ok(PasteOutcome::TargetMismatch | PasteOutcome::Unsupported) => {
            notify_copied(app);
        }
        Err(err) => {
            warn!("paste failed: {err}");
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
