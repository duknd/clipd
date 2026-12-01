// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE Plasma RemoteDesktop portal paste with `Request::Response` waiting, persistent
//! session reuse, `Registry.Register`, and `0600` `restore_token` persistence.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use clipd_core::paths::write_atomic_0600;
use clipd_core::{AppPaths, PasteKey, APP_ID};
use gio::prelude::*;
use log::{debug, warn};

use crate::backend::{BackendError, PasteOutcome};

const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const REMOTE_DESKTOP_IFACE: &str = "org.freedesktop.portal.RemoteDesktop";
const REQUEST_IFACE: &str = "org.freedesktop.portal.Request";
const REGISTRY_IFACE: &str = "org.freedesktop.host.portal.Registry";

// Linux evdev keycodes (linux/input-event-codes.h)
const KEY_LEFTCTRL: i32 = 29;
const KEY_LEFTSHIFT: i32 = 42;
const KEY_V: i32 = 47;
const KEY_INSERT: i32 = 110;

const PORTAL_TIMEOUT: Duration = Duration::from_secs(10);

static TOKEN_SEQ: AtomicU64 = AtomicU64::new(1);
static CACHED_SESSION: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn session_cache() -> &'static Mutex<Option<String>> {
    CACHED_SESSION.get_or_init(|| Mutex::new(None))
}

fn next_token(prefix: &str) -> String {
    let seq = TOKEN_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{}_{seq}", std::process::id())
}

/// Attempt to paste on KDE Plasma via `org.freedesktop.portal.RemoteDesktop`.
/// Returns `Ok(PasteOutcome::Unsupported)` when unavailable or permission is denied.
pub async fn paste_via_portal(key: PasteKey) -> Result<PasteOutcome, BackendError> {
    let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else {
        return Ok(PasteOutcome::Unsupported);
    };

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

    // Reuse an existing persistent session if available.
    let existing = session_cache().lock().ok().and_then(|g| g.clone());
    if let Some(session_path) = existing {
        if emit_paste_keys(&proxy, &session_path, key).await.is_ok() {
            return Ok(PasteOutcome::Done);
        }
        if let Ok(mut g) = session_cache().lock() {
            *g = None;
        }
    }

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

    let Some(session_path) = create_and_start_session(&bus, &proxy).await? else {
        return Ok(PasteOutcome::Unsupported);
    };

    if emit_paste_keys(&proxy, &session_path, key).await.is_ok() {
        if let Ok(mut g) = session_cache().lock() {
            *g = Some(session_path);
        }
        Ok(PasteOutcome::Done)
    } else {
        Ok(PasteOutcome::Unsupported)
    }
}

async fn create_and_start_session(
    bus: &gio::DBusConnection,
    proxy: &gio::DBusProxy,
) -> Result<Option<String>, BackendError> {
    let sender_id = bus
        .unique_name()
        .map(|n| n.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    if sender_id.is_empty() {
        return Ok(None);
    }

    // 1. CreateSession
    let create_ht = next_token("clipd_c");
    let session_token = next_token("clipd_s");
    let create_opts = glib::VariantDict::new(None);
    create_opts.insert("handle_token", create_ht.as_str());
    create_opts.insert("session_handle_token", session_token.as_str());

    let Some((code, results)) = call_portal_request(
        bus,
        proxy,
        &sender_id,
        &create_ht,
        "CreateSession",
        glib::Variant::tuple_from_iter([create_opts.end()]),
    )
    .await?
    else {
        return Ok(None);
    };
    if code != 0 {
        return Ok(None);
    }
    let session_handle = results
        .lookup_value("session_handle", Some(glib::VariantTy::STRING))
        .and_then(|v| v.get::<String>())
        .unwrap_or_else(|| {
            format!("/org/freedesktop/portal/desktop/session/{sender_id}/{session_token}")
        });

    let Ok(session_obj) = glib::variant::ObjectPath::try_from(session_handle.as_str()) else {
        return Ok(None);
    };

    // 2. SelectDevices (keyboard = 1, persist_mode = 2 Persistent)
    let token_path = portal_token_path();
    let saved_token = token_path
        .as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let sel_ht = next_token("clipd_d");
    let sel_opts = glib::VariantDict::new(None);
    sel_opts.insert("handle_token", sel_ht.as_str());
    sel_opts.insert("types", 1u32);
    sel_opts.insert("persist_mode", 2u32);
    if let Some(tok) = &saved_token {
        sel_opts.insert("restore_token", tok.as_str());
    }

    let Some((code, _)) = call_portal_request(
        bus,
        proxy,
        &sender_id,
        &sel_ht,
        "SelectDevices",
        glib::Variant::tuple_from_iter([session_obj.to_variant(), sel_opts.end()]),
    )
    .await?
    else {
        return Ok(None);
    };
    if code != 0 {
        return Ok(None);
    }

    // 3. Start
    let start_ht = next_token("clipd_st");
    let start_opts = glib::VariantDict::new(None);
    start_opts.insert("handle_token", start_ht.as_str());

    let Some((code, start_results)) = call_portal_request(
        bus,
        proxy,
        &sender_id,
        &start_ht,
        "Start",
        glib::Variant::tuple_from_iter([
            session_obj.to_variant(),
            "".to_variant(),
            start_opts.end(),
        ]),
    )
    .await?
    else {
        return Ok(None);
    };
    if code != 0 {
        return Ok(None);
    }

    if let (Some(path), Some(new_token)) = (
        token_path,
        start_results
            .lookup_value("restore_token", Some(glib::VariantTy::STRING))
            .and_then(|v| v.get::<String>()),
    ) {
        if let Err(err) = write_atomic_0600(&path, new_token.as_bytes()) {
            warn!("failed to persist portal restore_token: {err}");
        }
    }

    Ok(Some(session_handle))
}

async fn call_portal_request(
    bus: &gio::DBusConnection,
    proxy: &gio::DBusProxy,
    sender_id: &str,
    handle_token: &str,
    method: &str,
    params: glib::Variant,
) -> Result<Option<(u32, glib::VariantDict)>, BackendError> {
    let req_path = format!("/org/freedesktop/portal/desktop/request/{sender_id}/{handle_token}");
    let (tx, rx) = async_channel::bounded::<Option<(u32, glib::Variant)>>(1);

    let sub_tx = tx.clone();
    let sub_id = bus.signal_subscribe(
        Some(PORTAL_BUS),
        Some(REQUEST_IFACE),
        Some("Response"),
        Some(&req_path),
        None,
        gio::DBusSignalFlags::NO_MATCH_RULE,
        move |_conn, _sender, _path, _iface, _sig, params| {
            let code = params.child_value(0).get::<u32>().unwrap_or(2);
            let dict = params.child_value(1);
            let _ = sub_tx.try_send(Some((code, dict)));
        },
    );

    let call_res = proxy
        .call_future(method, Some(&params), gio::DBusCallFlags::NONE, 2000)
        .await;
    if call_res.is_err() {
        bus.signal_unsubscribe(sub_id);
        return Ok(None);
    }

    let timeout_id = glib::timeout_add_local_once(PORTAL_TIMEOUT, move || {
        let _ = tx.try_send(None);
    });
    let out = match rx.recv().await {
        Ok(Some((code, dict_variant))) => {
            timeout_id.remove();
            Some((code, glib::VariantDict::new(Some(&dict_variant))))
        }
        _ => None,
    };
    bus.signal_unsubscribe(sub_id);
    Ok(out)
}

async fn emit_paste_keys(
    proxy: &gio::DBusProxy,
    session_handle: &str,
    key: PasteKey,
) -> Result<(), BackendError> {
    let session_obj = glib::variant::ObjectPath::try_from(session_handle)
        .map_err(|e| BackendError::Protocol(e.to_string()))?;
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
                .map_err(|e| BackendError::Protocol(e.to_string()))
        }
    };

    match key {
        PasteKey::CtrlV => {
            emit(KEY_LEFTCTRL, 1).await?;
            emit(KEY_V, 1).await?;
            emit(KEY_V, 0).await?;
            emit(KEY_LEFTCTRL, 0).await?;
        }
        PasteKey::CtrlShiftV => {
            emit(KEY_LEFTCTRL, 1).await?;
            emit(KEY_LEFTSHIFT, 1).await?;
            emit(KEY_V, 1).await?;
            emit(KEY_V, 0).await?;
            emit(KEY_LEFTSHIFT, 0).await?;
            emit(KEY_LEFTCTRL, 0).await?;
        }
        PasteKey::ShiftInsert => {
            emit(KEY_LEFTSHIFT, 1).await?;
            emit(KEY_INSERT, 1).await?;
            emit(KEY_INSERT, 0).await?;
            emit(KEY_LEFTSHIFT, 0).await?;
        }
    }
    Ok(())
}

fn portal_token_path() -> Option<PathBuf> {
    AppPaths::from_env()
        .ok()
        .map(|p| p.data_dir.join("portal-token"))
}
