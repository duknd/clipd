// SPDX-License-Identifier: GPL-3.0-or-later

//! D-Bus client for invoking `clipd` daemon GActions from `clipd-popup`.

use std::io::BufRead;
use std::sync::OnceLock;

use clipd_core::{PasteKey, TtlSetting, APP_ID};
use gio::prelude::*;

static SESSION_SECRET: OnceLock<String> = OnceLock::new();

/// Read the one-time per-spawn secret from inherited stdin pipe.
pub fn init_secret_from_stdin() {
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    let secret = line.trim().to_string();
    let _ = SESSION_SECRET.set(secret);
}

fn secret() -> &'static str {
    SESSION_SECRET.get().map(String::as_str).unwrap_or("")
}

fn activate_action(action_name: &str, param: Option<glib::Variant>) {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        log::warn!("failed to connect to session bus for action `{action_name}`");
        return;
    };

    let object_path = format!("/{}", APP_ID.replace('.', "/"));
    let param_vec: Vec<glib::Variant> = param.into_iter().collect();
    let args = glib::Variant::tuple_from_iter([
        action_name.to_variant(),
        param_vec.to_variant(),
        glib::VariantDict::new(None).end(),
    ]);

    if let Err(err) = bus.call_sync(
        Some(APP_ID),
        &object_path,
        "org.gtk.Actions",
        "Activate",
        Some(&args),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        1000,
        gio::Cancellable::NONE,
    ) {
        log::warn!("D-Bus action `{action_name}` failed: {err}");
    }
}

pub fn select(id: i64, paste: bool) {
    activate_action("select", Some((id, paste, secret()).to_variant()));
}

pub fn pin(id: i64, pinned: bool) {
    activate_action("pin", Some((id, pinned, secret()).to_variant()));
}

pub fn delete(id: i64) {
    activate_action("delete", Some((id, secret()).to_variant()));
}

pub fn clear() {
    activate_action("clear", None);
}

pub fn set_ttl(ttl: TtlSetting) {
    activate_action("set-ttl", Some((ttl.as_str(), secret()).to_variant()));
}

pub fn set_paste_key(key: PasteKey) {
    activate_action("set-paste-key", Some((key.as_str(), secret()).to_variant()));
}
