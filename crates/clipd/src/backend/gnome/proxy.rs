// SPDX-License-Identifier: GPL-3.0-or-later

//! `gio::DBusProxy` wrapper for `io.github.duknd.Clipd.Shell`.

use clipd_core::limits::{MAX_IMAGE_BYTES, MAX_TEXT_BYTES};
use clipd_core::PasteKey;
use gio::prelude::*;
use log::{debug, warn};

use crate::backend::{
    choose_format, AppIdentity, BackendError, BackendEvent, ClipContent, ClipFormat, PasteOutcome,
    Target, TargetId,
};

pub const SHELL_BUS_NAME: &str = "io.github.duknd.Clipd.Shell";
pub const SHELL_OBJ_PATH: &str = "/io/github/duknd/Clipd/Shell";
pub const SHELL_IFACE: &str = "io.github.duknd.Clipd.Shell";
pub const EXPECTED_PROTOCOL_VERSION: u32 = 1;

#[derive(Clone)]
pub struct GnomeProxy {
    proxy: gio::DBusProxy,
}

impl GnomeProxy {
    pub async fn connect(
        events_tx: async_channel::Sender<BackendEvent>,
    ) -> Result<Self, BackendError> {
        let proxy = gio::DBusProxy::for_bus_future(
            gio::BusType::Session,
            gio::DBusProxyFlags::DO_NOT_AUTO_START,
            None,
            SHELL_BUS_NAME,
            SHELL_OBJ_PATH,
            SHELL_IFACE,
        )
        .await
        .map_err(|e| BackendError::Unavailable(e.to_string()))?;

        let me = Self { proxy };
        let ver = me.protocol_version().await?;
        if ver != EXPECTED_PROTOCOL_VERSION {
            return Err(BackendError::Protocol(format!(
                "GNOME extension protocol version mismatch: got {ver}, expected {EXPECTED_PROTOCOL_VERSION}"
            )));
        }

        me.subscribe_signals(events_tx);
        Ok(me)
    }

    pub async fn protocol_version(&self) -> Result<u32, BackendError> {
        let res = self
            .proxy
            .call_future("ProtocolVersion", None, gio::DBusCallFlags::NONE, 1000)
            .await
            .map_err(|e| BackendError::Protocol(e.to_string()))?;
        Ok(res.child_value(0).get::<u32>().unwrap_or(0))
    }

    pub async fn get_content(&self, mime: &str) -> Result<Vec<u8>, BackendError> {
        let res = self
            .proxy
            .call_future(
                "GetContent",
                Some(&glib::Variant::tuple_from_iter([mime.to_variant()])),
                gio::DBusCallFlags::NONE,
                2500,
            )
            .await
            .map_err(|e| BackendError::Protocol(e.to_string()))?;

        let bytes = res
            .child_value(0)
            .get::<Vec<u8>>()
            .ok_or_else(|| BackendError::Protocol("unexpected GetContent return type".into()))?;
        let limit = if mime == "image/png" {
            MAX_IMAGE_BYTES
        } else {
            MAX_TEXT_BYTES
        };
        if bytes.len() > limit {
            return Err(BackendError::Protocol(format!(
                "GNOME GetContent exceeded {limit} bytes"
            )));
        }
        Ok(bytes)
    }

    pub async fn set_content(&self, content: ClipContent) -> Result<(), BackendError> {
        let (mime, bytes): (&str, Vec<u8>) = match content {
            ClipContent::Text(s) => ("text/plain;charset=utf-8", s.into_bytes()),
            ClipContent::Image { png } => ("image/png", png),
        };
        self.proxy
            .call_future(
                "SetContent",
                Some(&glib::Variant::tuple_from_iter([
                    mime.to_variant(),
                    bytes.to_variant(),
                ])),
                gio::DBusCallFlags::NONE,
                2000,
            )
            .await
            .map_err(|e| BackendError::Protocol(e.to_string()))?;
        Ok(())
    }

    pub async fn capture_target(&self) -> Option<Target> {
        let res = self
            .proxy
            .call_future("CaptureTarget", None, gio::DBusCallFlags::NONE, 500)
            .await
            .ok()?;

        let window_id: u64 = res.child_value(0).get()?;
        if window_id == 0 {
            return None;
        }
        let wm_class: String = res.child_value(1).get().unwrap_or_default();
        let wm_instance: String = res.child_value(2).get().unwrap_or_default();
        let gtk_app_id: String = res.child_value(3).get().unwrap_or_default();

        Some(Target {
            id: TargetId::MetaWindow(window_id),
            app: AppIdentity {
                class: non_empty(wm_class),
                instance: non_empty(wm_instance),
                app_id: non_empty(gtk_app_id),
            },
        })
    }

    pub async fn paste_into(
        &self,
        window_id: u64,
        key: PasteKey,
    ) -> Result<PasteOutcome, BackendError> {
        let key_str = match key {
            PasteKey::CtrlV => "ctrl-v",
            PasteKey::CtrlShiftV => "ctrl-shift-v",
            PasteKey::ShiftInsert => "shift-insert",
        };
        let res = self
            .proxy
            .call_future(
                "PasteInto",
                Some(&glib::Variant::tuple_from_iter([
                    window_id.to_variant(),
                    key_str.to_variant(),
                ])),
                gio::DBusCallFlags::NONE,
                1500,
            )
            .await;

        match res {
            Ok(_) => Ok(PasteOutcome::Done),
            Err(err) => {
                let msg = err.to_string();
                if msg.contains("TargetMismatch") || msg.contains("Expired") {
                    Ok(PasteOutcome::TargetMismatch)
                } else {
                    Err(BackendError::Protocol(msg))
                }
            }
        }
    }

    fn subscribe_signals(&self, events_tx: async_channel::Sender<BackendEvent>) {
        let me = self.clone();
        self.proxy.connect_local("g-signal", false, move |values| {
            let sig_name: Option<String> = values.get(2).and_then(|v| v.get().ok());
            if sig_name.as_deref() != Some("ClipboardChanged") {
                return None;
            }
            let params = values.get(3).and_then(|v| v.get::<glib::Variant>().ok())?;
            let mimes: Vec<String> = params.child_value(0).get().unwrap_or_default();
            let Some((chosen, is_image)) = pick_gnome_mime(&mimes) else {
                debug!("GNOME ClipboardChanged had no supported mime: {mimes:?}");
                return None;
            };

            let me = me.clone();
            let events_tx = events_tx.clone();
            glib::MainContext::default().spawn_local(async move {
                match me.get_content(&chosen).await {
                    Ok(bytes) => {
                        let content = if is_image {
                            ClipContent::Image { png: bytes }
                        } else {
                            match String::from_utf8(bytes) {
                                Ok(text) if !text.is_empty() => ClipContent::Text(text),
                                Ok(_) => return,
                                Err(err) => {
                                    debug!("ignoring non-UTF8 GNOME clipboard text: {err}");
                                    return;
                                }
                            }
                        };
                        let _ = events_tx.try_send(BackendEvent::Changed(content));
                    }
                    Err(err) => warn!("failed to fetch GNOME clipboard content: {err}"),
                }
            });
            None
        });
    }
}

pub(crate) fn pick_gnome_mime(mimes: &[String]) -> Option<(String, bool)> {
    let text_mime = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"]
        .into_iter()
        .find(|c| mimes.iter().any(|m| m == c));
    let has_png = mimes.iter().any(|m| m == "image/png");

    match choose_format(text_mime.is_some(), has_png)? {
        ClipFormat::Text => Some((text_mime?.into(), false)),
        ClipFormat::Image => Some(("image/png".into(), true)),
    }
}

fn non_empty(s: String) -> Option<String> {
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_text_over_png_mime() {
        let mimes = vec![
            "text/plain".to_string(),
            "image/png".to_string(),
            "text/plain;charset=utf-8".to_string(),
        ];
        assert_eq!(
            pick_gnome_mime(&mimes),
            Some(("text/plain;charset=utf-8".into(), false))
        );
        assert_eq!(
            pick_gnome_mime(&["image/png".to_string()]),
            Some(("image/png".into(), true))
        );
    }
}
