// SPDX-License-Identifier: GPL-3.0-or-later

//! Fast D-Bus activation path for `clipd --toggle` before initializing GTK.

use std::env;

use clipd_core::APP_ID;
use gio::prelude::*;

/// Read Wayland/X11 activation token from environment if set by the launcher/compositor.
pub fn read_activation_token() -> Option<String> {
    env::var("XDG_ACTIVATION_TOKEN")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            env::var("DESKTOP_STARTUP_ID")
                .ok()
                .filter(|v| !v.trim().is_empty())
        })
}

/// Attempt to invoke `org.gtk.Actions.Activate("toggle", [], platform_data)` on a running
/// instance without paying GTK initialization cost. Returns `true` if handled remotely.
pub fn try_remote_toggle() -> bool {
    try_remote_action("toggle")
}

/// Invoke any zero-argument GApplication action (`"toggle"`, `"quit"`, `"clear"`) on a running
/// primary instance without initializing GTK.
pub fn try_remote_action(action_name: &str) -> bool {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return false;
    };

    let object_path = format!("/{}", APP_ID.replace('.', "/"));
    let platform_data = if action_name == "toggle" {
        build_platform_data(read_activation_token().as_deref())
    } else {
        build_platform_data(None)
    };
    let params = glib::Variant::tuple_from_iter([
        action_name.to_variant(),
        Vec::<glib::Variant>::new().to_variant(),
        platform_data,
    ]);

    bus.call_sync(
        Some(APP_ID),
        &object_path,
        "org.gtk.Actions",
        "Activate",
        Some(&params),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        500,
        gio::Cancellable::NONE,
    )
    .is_ok()
}

/// Build `a{sv}` platform-data dictionary carrying `desktop-startup-id` when available.
pub fn build_platform_data(token: Option<&str>) -> glib::Variant {
    let dict = glib::VariantDict::new(None);
    if let Some(tok) = token {
        dict.insert("desktop-startup-id", tok);
        dict.insert("activation-token", tok);
    }
    dict.end()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_platform_data_variant_with_token() {
        let v = build_platform_data(Some("tok-123"));
        assert_eq!(v.type_().as_str(), "a{sv}");
        let empty = build_platform_data(None);
        assert_eq!(empty.type_().as_str(), "a{sv}");
    }
}
