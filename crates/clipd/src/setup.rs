// SPDX-License-Identifier: GPL-3.0-or-later

//! Desktop integration setup/unsetup (`--setup` / `--unsetup`) with keybinding backup.

use std::fs;
use std::path::{Path, PathBuf};

use clipd_core::paths::write_atomic_0600;
use clipd_core::AppPaths;
use gio::prelude::*;
use serde::{Deserialize, Serialize};

use crate::backend::detect::{detect_session, SessionKind};

pub const EXTENSION_UUIDS: [&str; 2] = ["clipd-legacy@duknd.github.io", "clipd@duknd.github.io"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SavedKeybindings {
    toggle_message_tray: Vec<String>,
}

fn setup_marker_path(paths: &AppPaths) -> PathBuf {
    paths.config_dir.join("setup-done")
}

fn saved_keys_path(paths: &AppPaths) -> PathBuf {
    paths.config_dir.join("saved-keybindings.toml")
}

pub fn has_setup_marker(paths: &AppPaths) -> bool {
    setup_marker_path(paths).exists()
}

/// Perform idempotent first-time setup (GNOME extension enable + `<Super>v` handoff).
pub fn run_setup(paths: &AppPaths) -> Result<(), String> {
    paths.ensure_dirs().map_err(|e| e.to_string())?;
    let marker = setup_marker_path(paths);
    if marker.exists() {
        return Ok(());
    }

    if detect_session() == SessionKind::GnomeWayland || is_gnome_desktop() {
        setup_gnome(paths)?;
        gio::Settings::sync();
        println!(
            "Đã cấu hình GNOME extension cho clipd. Đăng xuất và đăng nhập lại một lần để kích hoạt Super+V."
        );
    } else {
        println!(
            "Hãy gán phím tắt Super+V chạy lệnh `clipd --toggle` trong cài đặt DE/WM (xem docs/hotkeys.md)."
        );
    }

    write_atomic_0600(&marker, b"1\n").map_err(|e| e.to_string())?;
    Ok(())
}

/// Revert `--setup` changes: disable extension UUIDs, restore saved keybindings, remove marker.
pub fn run_unsetup(paths: &AppPaths) -> Result<(), String> {
    if has_gsettings_schema("org.gnome.shell") {
        let shell_settings = gio::Settings::new("org.gnome.shell");
        let current: Vec<String> = shell_settings
            .strv("enabled-extensions")
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        let updated = remove_extension_uuids(&current);
        let refs: Vec<&str> = updated.iter().map(String::as_str).collect();
        shell_settings
            .set_strv("enabled-extensions", refs)
            .map_err(|e| format!("failed to revert enabled-extensions: {e}"))?;
    }

    let saved_path = saved_keys_path(paths);
    if saved_path.exists() && has_gsettings_schema("org.gnome.shell.keybindings") {
        let raw = fs::read_to_string(&saved_path).map_err(|e| e.to_string())?;
        let saved: SavedKeybindings = toml::from_str(&raw).map_err(|e| e.to_string())?;
        let kb = gio::Settings::new("org.gnome.shell.keybindings");
        let refs: Vec<&str> = saved
            .toggle_message_tray
            .iter()
            .map(String::as_str)
            .collect();
        kb.set_strv("toggle-message-tray", refs)
            .map_err(|e| format!("failed to restore toggle-message-tray: {e}"))?;
    }

    gio::Settings::sync();
    remove_if_exists(&saved_path);
    remove_if_exists(&setup_marker_path(paths));
    println!("Đã gỡ cấu hình desktop của clipd và khôi phục phím tắt gốc.");
    Ok(())
}

fn setup_gnome(paths: &AppPaths) -> Result<(), String> {
    if has_gsettings_schema("org.gnome.shell") {
        let shell_settings = gio::Settings::new("org.gnome.shell");
        let current: Vec<String> = shell_settings
            .strv("enabled-extensions")
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        let updated = add_extension_uuids(&current);
        let refs: Vec<&str> = updated.iter().map(String::as_str).collect();
        shell_settings
            .set_strv("enabled-extensions", refs)
            .map_err(|e| format!("failed to update enabled-extensions: {e}"))?;
    }

    if has_gsettings_schema("org.gnome.shell.keybindings") {
        let kb = gio::Settings::new("org.gnome.shell.keybindings");
        let current: Vec<String> = kb
            .strv("toggle-message-tray")
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        let saved_path = saved_keys_path(paths);
        if !saved_path.exists() {
            let saved = SavedKeybindings {
                toggle_message_tray: current.clone(),
            };
            let encoded = toml::to_string_pretty(&saved).map_err(|e| e.to_string())?;
            write_atomic_0600(&saved_path, encoded.as_bytes()).map_err(|e| e.to_string())?;
        }
        let filtered = strip_super_v(&current);
        let refs: Vec<&str> = filtered.iter().map(String::as_str).collect();
        kb.set_strv("toggle-message-tray", refs)
            .map_err(|e| format!("failed to update toggle-message-tray: {e}"))?;
    }

    Ok(())
}

fn has_gsettings_schema(schema_id: &str) -> bool {
    gio::SettingsSchemaSource::default()
        .and_then(|src| src.lookup(schema_id, true))
        .is_some()
}

fn is_gnome_desktop() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .any(|p| p.eq_ignore_ascii_case("gnome"))
}

fn remove_if_exists(path: &Path) {
    let _ = fs::remove_file(path);
}

pub(crate) fn add_extension_uuids(current: &[String]) -> Vec<String> {
    let mut out = current.to_vec();
    for uuid in EXTENSION_UUIDS {
        if !out.iter().any(|u| u == uuid) {
            out.push(uuid.to_string());
        }
    }
    out
}

pub(crate) fn remove_extension_uuids(current: &[String]) -> Vec<String> {
    current
        .iter()
        .filter(|u| !EXTENSION_UUIDS.contains(&u.as_str()))
        .cloned()
        .collect()
}

pub(crate) fn strip_super_v(bindings: &[String]) -> Vec<String> {
    bindings
        .iter()
        .filter(|b| !b.eq_ignore_ascii_case("<Super>v"))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_and_removes_extension_uuids_idempotently() {
        let base = vec!["ubuntu-dock@ubuntu.com".to_string()];
        let added = add_extension_uuids(&base);
        assert_eq!(added.len(), 3);
        let added_again = add_extension_uuids(&added);
        assert_eq!(added_again, added);

        let removed = remove_extension_uuids(&added);
        assert_eq!(removed, base);
    }

    #[test]
    fn strips_super_v_and_roundtrips_saved_keybindings() {
        let orig = vec!["<Super>v".to_string(), "<Super>m".to_string()];
        assert_eq!(strip_super_v(&orig), vec!["<Super>m".to_string()]);

        let saved = SavedKeybindings {
            toggle_message_tray: orig.clone(),
        };
        let encoded = toml::to_string_pretty(&saved).expect("encode");
        let decoded: SavedKeybindings = toml::from_str(&encoded).expect("decode");
        assert_eq!(decoded, saved);
    }
}
