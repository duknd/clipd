// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE Plasma RemoteDesktop portal paste fallback with `Registry.Register` and `0600` token.

use std::fs;
use std::path::PathBuf;

use clipd_core::paths::write_atomic_0600;
use clipd_core::{AppPaths, PasteKey, APP_ID};
use gio::prelude::*;
use log::{debug, warn};

use crate::backend::{BackendError, PasteOutcome};

const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const REMOTE_DESKTOP_IFACE: &str = "org.freedesktop.portal.RemoteDesktop";
const REGISTRY_IFACE: &str = "org.freedesktop.host.portal.Registry";

// Linux evdev keycodes (linux/input-event-codes.h)
const KEY_LEFTCTRL: i32 = 29;
const KEY_LEFTSHIFT: i32 = 42;
const KEY_V: i32 = 47;
const KEY_INSERT: i32 = 110;

/// Attempt to paste on KDE Plasma via `org.freedesktop.portal.RemoteDesktop`.
/// Returns `Ok(PasteOutcome::Unsupported)` when the portal is unavailable or permission is denied.
pub async fn paste_via_portal(key: PasteKey) -> Result<PasteOutcome, BackendError> {
    let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else {
        return Ok(PasteOutcome::Unsupported);
    };

    // Best-effort registration for xdg-desktop-portal >= 1.19.4
    let reg_opts = glib::VariantDict::new(None).end();
    let _ = bus
        .call_future(
            Some(PORTAL_BUS),
            PORTAL_PATH,
            REGISTRY_IFACE,
            "Register",
            Some(&glib::Variant::tuple_from_iter([
                APP_ID.to_variant(),
                reg_opts,
            ])),
            None,
            gio::DBusCallFlags::NONE,
            1000,
        )
        .await;

    let token_path = portal_token_path();
    let saved_token = token_path
        .as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let proxy = match gio::DBusProxy::for_bus_future(
        gio::BusType::Session,
        gio::DBusProxyFlags::NONE,
        None,
        PORTAL_BUS,
        PORTAL_PATH,
        REMOTE_DESKTOP_IFACE,
    )
    .await
    {
        Ok(p) => p,
        Err(err) => {
            debug!("RemoteDesktop portal unavailable: {err}");
            return Ok(PasteOutcome::Unsupported);
        }
    };

    // 1. CreateSession
    let session_token = format!("clipd_s_{}", std::process::id());
    let create_opts = glib::VariantDict::new(None);
    create_opts.insert("handle_token", "clipd_h_create");
    create_opts.insert("session_handle_token", session_token.as_str());
    let Ok(create_res) = proxy
        .call_future(
            "CreateSession",
            Some(&glib::Variant::tuple_from_iter([create_opts.end()])),
            gio::DBusCallFlags::NONE,
            2000,
        )
        .await
    else {
        return Ok(PasteOutcome::Unsupported);
    };
    let req_path: String = create_res.child_value(0).get().unwrap_or_default();
    if req_path.is_empty() {
        return Ok(PasteOutcome::Unsupported);
    }

    let sender_id = bus
        .unique_name()
        .map(|n| n.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let session_handle =
        format!("/org/freedesktop/portal/desktop/session/{sender_id}/{session_token}");

    // 2. SelectDevices (keyboard = 1, persist_mode = 2 Persistent)
    let sel_opts = glib::VariantDict::new(None);
    sel_opts.insert("handle_token", "clipd_h_select");
    sel_opts.insert("types", 1u32);
    sel_opts.insert("persist_mode", 2u32);
    if let Some(tok) = &saved_token {
        sel_opts.insert("restore_token", tok.as_str());
    }
    if proxy
        .call_future(
            "SelectDevices",
            Some(&glib::Variant::tuple_from_iter([
                glib::variant::ObjectPath::try_from(session_handle.as_str())
                    .map_err(|e| BackendError::Protocol(e.to_string()))?
                    .to_variant(),
                sel_opts.end(),
            ])),
            gio::DBusCallFlags::NONE,
            2000,
        )
        .await
        .is_err()
    {
        return Ok(PasteOutcome::Unsupported);
    }

    // 3. Start (if user previously granted persistent token, no dialog appears; otherwise
    // KDE may prompt once and return Unsupported if denied)
    let start_opts = glib::VariantDict::new(None);
    start_opts.insert("handle_token", "clipd_h_start");
    let session_obj = glib::variant::ObjectPath::try_from(session_handle.as_str())
        .map_err(|e| BackendError::Protocol(e.to_string()))?;
    if proxy
        .call_future(
            "Start",
            Some(&glib::Variant::tuple_from_iter([
                session_obj.to_variant(),
                "".to_variant(),
                start_opts.end(),
            ])),
            gio::DBusCallFlags::NONE,
            3000,
        )
        .await
        .is_err()
    {
        return Ok(PasteOutcome::Unsupported);
    }

    // 4. Emit paste keystrokes via NotifyKeyboardKeycode
    let empty_opts = glib::VariantDict::new(None).end();
    let emit = |keycode: i32, pressed: u32| {
        let proxy = proxy.clone();
        let session_obj = session_obj.clone();
        let empty_opts = empty_opts.clone();
        async move {
            proxy
                .call_future(
                    "NotifyKeyboardKeycode",
                    Some(&glib::Variant::tuple_from_iter([
                        session_obj.to_variant(),
                        empty_opts,
                        keycode.to_variant(),
                        pressed.to_variant(),
                    ])),
                    gio::DBusCallFlags::NONE,
                    1000,
                )
                .await
        }
    };

    let res = match key {
        PasteKey::CtrlV => {
            let _ = emit(KEY_LEFTCTRL, 1).await;
            let _ = emit(KEY_V, 1).await;
            let _ = emit(KEY_V, 0).await;
            emit(KEY_LEFTCTRL, 0).await
        }
        PasteKey::CtrlShiftV => {
            let _ = emit(KEY_LEFTCTRL, 1).await;
            let _ = emit(KEY_LEFTSHIFT, 1).await;
            let _ = emit(KEY_V, 1).await;
            let _ = emit(KEY_V, 0).await;
            let _ = emit(KEY_LEFTSHIFT, 0).await;
            emit(KEY_LEFTCTRL, 0).await
        }
        PasteKey::ShiftInsert => {
            let _ = emit(KEY_LEFTSHIFT, 1).await;
            let _ = emit(KEY_INSERT, 1).await;
            let _ = emit(KEY_INSERT, 0).await;
            emit(KEY_LEFTSHIFT, 0).await
        }
    };

    if let Some(path) = token_path {
        if let Some(tok) = saved_token {
            if let Err(err) = write_atomic_0600(&path, tok.as_bytes()) {
                warn!("failed to persist portal token: {err}");
            }
        }
    }

    if res.is_ok() {
        Ok(PasteOutcome::Done)
    } else {
        Ok(PasteOutcome::Unsupported)
    }
}

fn portal_token_path() -> Option<PathBuf> {
    AppPaths::from_env()
        .ok()
        .map(|p| p.data_dir.join("portal-token"))
}
