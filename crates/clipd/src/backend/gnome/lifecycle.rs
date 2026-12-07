// SPDX-License-Identifier: GPL-3.0-or-later

//! Lifecycle watcher for `io.github.duknd.Clipd.Shell` (screen lock / shell restart).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gio::BusNameWatcherFlags;
use log::{info, warn};

use crate::backend::BackendEvent;

use super::proxy::{GnomeProxy, SHELL_BUS_NAME};
use super::verify::verify_gnome_shell_owner;

/// Watch `io.github.duknd.Clipd.Shell` and maintain an authenticated `GnomeProxy`.
/// Returns an unwatch closure that stops watching when invoked.
pub fn watch_extension_lifecycle(
    proxy_slot: Rc<RefCell<Option<GnomeProxy>>>,
    events_tx: async_channel::Sender<BackendEvent>,
) -> Box<dyn FnOnce()> {
    let missing_timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));

    let schedule_missing_warning = {
        let missing_timer = missing_timer.clone();
        let events_tx = events_tx.clone();
        move || {
            if missing_timer.borrow().is_some() {
                return;
            }
            let missing_timer_inner = missing_timer.clone();
            let events_tx = events_tx.clone();
            let id = glib::timeout_add_local_once(Duration::from_secs(10), move || {
                *missing_timer_inner.borrow_mut() = None;
                let _ = events_tx.try_send(BackendEvent::Unavailable(
                    "GNOME Shell extension chưa bật hoặc không phản hồi (hãy chạy `clipd --setup` hoặc bật extension `clipd`).".into(),
                ));
            });
            *missing_timer.borrow_mut() = Some(id);
        }
    };

    // Start initial 10s grace timer until extension appears
    schedule_missing_warning();

    let appeared_tx = events_tx.clone();
    let appeared_slot = proxy_slot.clone();
    let appeared_timer = missing_timer.clone();

    let vanished_slot = proxy_slot;

    let watch_id = gio::bus_watch_name(
        gio::BusType::Session,
        SHELL_BUS_NAME,
        BusNameWatcherFlags::NONE,
        move |conn, _name, owner| {
            if let Err(err) = verify_gnome_shell_owner(&conn, owner) {
                warn!("{err}");
                return;
            }
            if let Some(id) = appeared_timer.borrow_mut().take() {
                id.remove();
            }
            let slot = appeared_slot.clone();
            let tx = appeared_tx.clone();
            glib::MainContext::default().spawn_local(async move {
                match GnomeProxy::connect(tx.clone()).await {
                    Ok(proxy) => {
                        *slot.borrow_mut() = Some(proxy);
                        let _ = tx.try_send(BackendEvent::Available);
                        info!("GNOME extension bridge connected");
                    }
                    Err(err) => {
                        warn!("failed to connect GNOME extension proxy: {err}");
                        let _ = tx.try_send(BackendEvent::Unavailable(err.to_string()));
                    }
                }
            });
        },
        // The shell drops the extension while the screen is locked and brings it back on
        // unlock, so a vanish is routine: log it, no desktop notification.
        move |_conn, _name| {
            *vanished_slot.borrow_mut() = None;
            info!("GNOME extension bridge gone (screen lock or shell restart)");
        },
    );
    Box::new(move || gio::bus_unwatch_name(watch_id))
}
