// SPDX-License-Identifier: GPL-3.0-or-later

//! Runtime session and compositor detection.

use std::env;

/// Detected display server / compositor environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    X11,
    GnomeWayland,
    WaylandDataControl,
    Unsupported,
}

/// Detect the active graphical session from standard XDG/display environment variables.
pub fn detect_session() -> SessionKind {
    let session_type = env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let wayland_display = env::var("WAYLAND_DISPLAY").unwrap_or_default();
    let display = env::var("DISPLAY").unwrap_or_default();
    let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();

    detect_session_from(&session_type, &wayland_display, &display, &desktop)
}

pub(crate) fn detect_session_from(
    session_type: &str,
    wayland_display: &str,
    display: &str,
    desktop: &str,
) -> SessionKind {
    let is_wayland =
        session_type.eq_ignore_ascii_case("wayland") || !wayland_display.trim().is_empty();
    let is_x11 = session_type.eq_ignore_ascii_case("x11") || !display.trim().is_empty();

    if is_wayland {
        let is_gnome = desktop
            .split(':')
            .any(|part| part.eq_ignore_ascii_case("gnome"));
        if is_gnome {
            SessionKind::GnomeWayland
        } else {
            SessionKind::WaylandDataControl
        }
    } else if is_x11 {
        SessionKind::X11
    } else {
        SessionKind::Unsupported
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_gnome_wayland_x11_and_wlroots() {
        assert_eq!(
            detect_session_from("wayland", "wayland-0", ":0", "ubuntu:GNOME"),
            SessionKind::GnomeWayland
        );
        assert_eq!(
            detect_session_from("wayland", "wayland-1", "", "Hyprland"),
            SessionKind::WaylandDataControl
        );
        assert_eq!(
            detect_session_from("x11", "", ":0", "GNOME"),
            SessionKind::X11
        );
        assert_eq!(
            detect_session_from("", "", "", ""),
            SessionKind::Unsupported
        );
    }
}
