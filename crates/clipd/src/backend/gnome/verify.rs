// SPDX-License-Identifier: GPL-3.0-or-later

//! Verify that the `io.github.duknd.Clipd.Shell` D-Bus owner is `gnome-shell`.

use std::fs;

use gio::prelude::*;

use crate::backend::BackendError;

/// Verify `owner_name` belongs to a `gnome-shell` process via `GetConnectionUnixProcessID`
/// and `/proc/<pid>/comm`.
pub fn verify_gnome_shell_owner(
    bus: &gio::DBusConnection,
    owner_name: &str,
) -> Result<u32, BackendError> {
    let reply = bus
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetConnectionUnixProcessID",
            Some(&glib::Variant::tuple_from_iter([owner_name.to_variant()])),
            Some(glib::VariantTy::new("(u)").expect("valid variant type")),
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
        )
        .map_err(|e| BackendError::Protocol(format!("GetConnectionUnixProcessID failed: {e}")))?;

    let pid: u32 = reply.child_value(0).get::<u32>().unwrap_or(0);
    if pid == 0 {
        return Err(BackendError::Protocol(
            "invalid PID 0 for Shell owner".into(),
        ));
    }

    let comm_path = format!("/proc/{pid}/comm");
    let comm = fs::read_to_string(&comm_path)
        .map_err(|e| BackendError::Protocol(format!("failed to read {comm_path}: {e}")))?;
    if !is_gnome_shell_comm(&comm) {
        return Err(BackendError::Protocol(format!(
            "refusing untrusted D-Bus Shell owner pid={pid} comm={}",
            comm.trim()
        )));
    }
    Ok(pid)
}

pub(crate) fn is_gnome_shell_comm(comm: &str) -> bool {
    comm.trim() == "gnome-shell"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_gnome_shell_comm_name() {
        assert!(is_gnome_shell_comm("gnome-shell\n"));
        assert!(!is_gnome_shell_comm("python3\n"));
        assert!(!is_gnome_shell_comm("gnome-shell-fake\n"));
    }
}
