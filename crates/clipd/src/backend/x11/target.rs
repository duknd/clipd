// SPDX-License-Identifier: GPL-3.0-or-later

//! Active X11 window target capture (`_NET_ACTIVE_WINDOW` + `WM_CLASS`).

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, Window};

use crate::backend::{AppIdentity, Target, TargetId};

/// Read `_NET_ACTIVE_WINDOW` on `root`.
pub fn active_window<C: Connection>(
    conn: &C,
    root: Window,
    net_active_window: Atom,
) -> Option<u32> {
    let reply = conn
        .get_property(false, root, net_active_window, AtomEnum::WINDOW, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    let win = reply.value32()?.next()?;
    if win == 0 {
        None
    } else {
        Some(win)
    }
}

/// Capture the currently active X11 window and its `WM_CLASS` (instance, class).
pub fn capture_active_target<C: Connection>(
    conn: &C,
    root: Window,
    net_active_window: Atom,
) -> Option<Target> {
    let win = active_window(conn, root, net_active_window)?;
    let (instance, class) = read_wm_class(conn, win);
    Some(Target {
        id: TargetId::X11Window(win),
        app: AppIdentity {
            class,
            instance,
            app_id: None,
        },
    })
}

/// Check if `target` is still the active X11 window.
pub fn is_target_focused<C: Connection>(
    conn: &C,
    root: Window,
    net_active_window: Atom,
    target: &Target,
) -> bool {
    match target.id {
        TargetId::X11Window(win) => active_window(conn, root, net_active_window) == Some(win),
        _ => false,
    }
}

fn read_wm_class<C: Connection>(conn: &C, win: Window) -> (Option<String>, Option<String>) {
    let Ok(cookie) = conn.get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
    else {
        return (None, None);
    };
    let Ok(reply) = cookie.reply() else {
        return (None, None);
    };
    parse_wm_class(&reply.value)
}

pub(crate) fn parse_wm_class(raw: &[u8]) -> (Option<String>, Option<String>) {
    let mut parts = raw.split(|&b| b == 0).filter(|s| !s.is_empty());
    let instance = parts
        .next()
        .and_then(|s| std::str::from_utf8(s).ok())
        .map(String::from);
    let class = parts
        .next()
        .and_then(|s| std::str::from_utf8(s).ok())
        .map(String::from);
    (instance, class)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wm_class_null_delimited_pair() {
        let (inst, cls) = parse_wm_class(b"gnome-terminal-server\0Gnome-terminal\0");
        assert_eq!(inst.as_deref(), Some("gnome-terminal-server"));
        assert_eq!(cls.as_deref(), Some("Gnome-terminal"));
    }
}
