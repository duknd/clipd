// SPDX-License-Identifier: GPL-3.0-or-later

//! Popup process spawning, one-time stdin secret verification, and zombie reaping.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;

use crate::backend::{Backend, Target};

struct ActivePopup {
    pid: i32,
    secret: String,
    target: Option<Target>,
}

/// Tracks the currently running `clipd-popup` process, its captured target, and one-time secret.
#[derive(Clone, Default)]
pub struct PopupManager {
    active: Rc<RefCell<Option<ActivePopup>>>,
    /// True while a toggle is capturing the target and spawning the popup.
    spawning: Rc<Cell<bool>>,
}

impl PopupManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_running(&self) -> bool {
        self.active.borrow().is_some()
    }

    /// Verify and consume the one-time secret + captured target for `app.select`.
    pub fn take_select_target(&self, provided_secret: &str) -> Option<Option<Target>> {
        let mut guard = self.active.borrow_mut();
        let ap = guard.as_mut()?;
        if ap.secret.is_empty() || !constant_time_eq(&ap.secret, provided_secret) {
            return None;
        }
        ap.secret.clear();
        Some(ap.target.take())
    }

    /// Verify that `provided_secret` matches the currently running popup's session secret.
    pub fn verify_secret(&self, provided_secret: &str) -> bool {
        let guard = self.active.borrow();
        let Some(ap) = guard.as_ref() else {
            return false;
        };
        !ap.secret.is_empty() && constant_time_eq(&ap.secret, provided_secret)
    }

    /// Send SIGTERM to the running popup (if any) without blocking.
    pub fn terminate_if_running(&self) {
        if let Some(ap) = self.active.borrow().as_ref() {
            send_sigterm(ap.pid);
        }
    }

    /// Toggle popup visibility: send SIGTERM if running, otherwise capture target and spawn.
    pub fn toggle(&self, backend: &Backend, token: Option<String>) {
        if let Some(ap) = self.active.borrow().as_ref() {
            send_sigterm(ap.pid);
            return;
        }
        // Ignore repeated toggles while a previous spawn is still capturing the target,
        // otherwise two popups could be started.
        if self.spawning.replace(true) {
            return;
        }

        let toggle_ts = monotonic_ms();
        let backend = backend.clone();
        let active = self.active.clone();
        let spawning = self.spawning.clone();
        glib::MainContext::default().spawn_local(async move {
            let target = backend.capture_target().await;
            if active.borrow().is_none() {
                spawn_popup(&active, target, token, toggle_ts);
            }
            spawning.set(false);
        });
    }
}

/// Spawn `clipd-popup`, hand it the one-time secret over stdin, and reap it via GLib child watch.
fn spawn_popup(
    active: &Rc<RefCell<Option<ActivePopup>>>,
    target: Option<Target>,
    token: Option<String>,
    toggle_ts: i64,
) {
    let Some(secret) = generate_secret_hex() else {
        log::error!(
            "kernel CSPRNG unavailable; refusing to spawn clipd-popup without a session secret"
        );
        return;
    };
    let mut cmd = Command::new(resolve_popup_bin());
    cmd.stdin(Stdio::piped());
    cmd.env("CLIPD_TOGGLE_TS_MS", toggle_ts.to_string());
    if std::env::var_os("GSK_RENDERER").is_none() {
        cmd.env("GSK_RENDERER", "cairo");
    }
    if let Some(tok) = token.filter(|t| !t.trim().is_empty()) {
        cmd.env("XDG_ACTIVATION_TOKEN", &tok);
        cmd.env("DESKTOP_STARTUP_ID", &tok);
    }

    match cmd.spawn() {
        Ok(mut child) => {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = writeln!(stdin, "{secret}");
            }
            let pid = child.id() as i32;
            // GLib child_watch_add_local reaps the child process; avoid double-reap.
            std::mem::forget(child);

            *active.borrow_mut() = Some(ActivePopup {
                pid,
                secret,
                target,
            });

            let active_watch = active.clone();
            glib::child_watch_add_local(glib::Pid(pid), move |_, _| {
                let mut guard = active_watch.borrow_mut();
                if guard.as_ref().is_some_and(|ap| ap.pid == pid) {
                    *guard = None;
                }
            });
        }
        Err(err) => {
            log::error!("failed to spawn clipd-popup: {err}");
        }
    }
}

fn send_sigterm(pid: i32) {
    #[cfg(unix)]
    // SAFETY: `pid` is a live child PID tracked by `child_watch_add_local`.
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
}

fn resolve_popup_bin() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("clipd-popup");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    PathBuf::from("clipd-popup")
}

fn monotonic_ms() -> i64 {
    #[cfg(unix)]
    // SAFETY: `clock_gettime` with `CLOCK_MONOTONIC` writes a valid `timespec`.
    unsafe {
        let mut ts = std::mem::MaybeUninit::<libc::timespec>::uninit();
        if libc::clock_gettime(libc::CLOCK_MONOTONIC, ts.as_mut_ptr()) == 0 {
            let ts = ts.assume_init();
            return ts.tv_sec * 1_000 + ts.tv_nsec / 1_000_000;
        }
    }
    0
}

/// Generate a 128-bit hex session secret from the kernel CSPRNG (`getrandom(2)`).
/// Returns `None` when randomness is unavailable so callers fail closed.
fn generate_secret_hex() -> Option<String> {
    let mut bytes = [0u8; 16];
    let mut filled = 0usize;
    while filled < bytes.len() {
        let remaining = &mut bytes[filled..];
        // SAFETY: `getrandom` writes at most `remaining.len()` bytes into `remaining`.
        let n = unsafe { libc::getrandom(remaining.as_mut_ptr().cast(), remaining.len(), 0) };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        filled += n as usize;
    }
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_verification_and_one_time_select_consume() {
        let mgr = PopupManager::new();
        assert!(!mgr.verify_secret("anything"));
        assert!(mgr.take_select_target("anything").is_none());

        *mgr.active.borrow_mut() = Some(ActivePopup {
            pid: 999999,
            secret: "deadbeef01234567".to_string(),
            target: None,
        });

        assert!(!mgr.verify_secret("wrong"));
        assert!(mgr.take_select_target("wrong").is_none());
        assert!(mgr.verify_secret("deadbeef01234567"));

        let consumed = mgr.take_select_target("deadbeef01234567");
        assert!(consumed.is_some());
        // Replay with the same secret must be rejected
        assert!(mgr.take_select_target("deadbeef01234567").is_none());
        assert!(!mgr.verify_secret("deadbeef01234567"));
    }

    #[test]
    fn generates_distinct_128_bit_hex_secrets() {
        let a = generate_secret_hex().expect("getrandom available");
        let b = generate_secret_hex().expect("getrandom available");
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn repeated_toggle_while_spawning_is_ignored() {
        let mgr = PopupManager::new();
        assert!(!mgr.spawning.replace(true));
        // A second toggle observes the in-flight spawn and must not start another one.
        assert!(mgr.spawning.replace(true));
    }
}
