// SPDX-License-Identifier: GPL-3.0-or-later

//! Case-insensitive terminal matching across X11 WM_CLASS and Wayland app_id.

use clipd_core::{Config, PasteKey};

use crate::backend::AppIdentity;

/// Return `true` if any identifier (`class`, `instance`, or `app_id`) matches `terminal_apps`
/// case-insensitively.
pub fn is_terminal(app: &AppIdentity, terminal_apps: &[String]) -> bool {
    let candidates = [&app.class, &app.instance, &app.app_id];
    candidates.into_iter().flatten().any(|ident| {
        let ident = ident.trim();
        !ident.is_empty()
            && terminal_apps
                .iter()
                .any(|term| term.eq_ignore_ascii_case(ident))
    })
}

/// Pick the appropriate paste shortcut for `app` (Ctrl+Shift+V for terminals, otherwise config).
pub fn pick_paste_key(app: &AppIdentity, config: &Config) -> PasteKey {
    if is_terminal(app, &config.terminal_apps) {
        PasteKey::CtrlShiftV
    } else {
        config.paste_key
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_terminal_case_insensitively_across_fields() {
        let cfg = Config::default();

        let x11_term = AppIdentity {
            class: Some("alacritty".into()),
            instance: Some("Alacritty".into()),
            app_id: None,
        };
        assert_eq!(pick_paste_key(&x11_term, &cfg), PasteKey::CtrlShiftV);

        let wayland_term = AppIdentity {
            class: None,
            instance: None,
            app_id: Some("ORG.GNOME.TERMINAL".into()),
        };
        assert_eq!(pick_paste_key(&wayland_term, &cfg), PasteKey::CtrlShiftV);

        let browser = AppIdentity {
            class: Some("Firefox".into()),
            instance: Some("Navigator".into()),
            app_id: Some("firefox".into()),
        };
        assert_eq!(pick_paste_key(&browser, &cfg), PasteKey::CtrlV);
    }
}
