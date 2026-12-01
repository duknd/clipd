// SPDX-License-Identifier: GPL-3.0-or-later

//! Wayland data-control backend (`ext-data-control-v1` primary, `zwlr-data-control-v1` fallback).

pub mod pipe_io;
pub mod portal_paste;
pub mod source;
pub mod toplevel;
pub mod vkbd;
pub mod watch;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;

use calloop::channel::{self, Event as ChannelEvent};
use calloop::EventLoop;
use calloop_wayland_source::WaylandSource;
use log::{error, info, warn};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
    zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};

use crate::backend::thread_handle::{BackendCmd, ThreadHandle};
use crate::backend::{BackendError, BackendEvent, PasteOutcome};

use self::source::SourceState;
use self::toplevel::ToplevelTracker;
use self::vkbd::paste_via_virtual_keyboard;
use self::vkbd::proto::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use self::vkbd::proto::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use self::watch::{as_borrowed_fd, create_pipe, spawn_pipe_reader, OfferCollector};

/// Spawn the Wayland data-control backend thread and return its async handle.
pub fn spawn(events_tx: async_channel::Sender<BackendEvent>) -> Result<ThreadHandle, BackendError> {
    let (cmd_tx, cmd_rx) = channel::channel::<BackendCmd>();
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), BackendError>>(1);

    thread::Builder::new()
        .name("clipd-datactl".into())
        .spawn(move || {
            if let Err(err) = run_wayland_loop(cmd_rx, events_tx.clone(), Some(ready_tx)) {
                error!("Wayland data-control backend exited: {err}");
                let _ = events_tx.try_send(BackendEvent::Unavailable(err.to_string()));
            }
        })
        .map_err(BackendError::Io)?;

    ready_rx.recv().map_err(|_| BackendError::ChannelClosed)??;

    Ok(ThreadHandle::new(cmd_tx))
}

struct WaylandState {
    conn: Connection,
    qh: QueueHandle<Self>,
    events_tx: async_channel::Sender<BackendEvent>,
    seat: Option<WlSeat>,
    ext_mgr: Option<ExtDataControlManagerV1>,
    wlr_mgr: Option<ZwlrDataControlManagerV1>,
    ext_dev: Option<ExtDataControlDeviceV1>,
    wlr_dev: Option<ZwlrDataControlDeviceV1>,
    ext_offers: HashMap<u32, Arc<Mutex<OfferCollector>>>,
    wlr_offers: HashMap<u32, Arc<Mutex<OfferCollector>>>,
    source_state: SourceState,
    ext_source: Option<ExtDataControlSourceV1>,
    wlr_source: Option<ZwlrDataControlSourceV1>,
    toplevel_mgr: Option<ZwlrForeignToplevelManagerV1>,
    toplevels: ToplevelTracker,
    vkbd_mgr: Option<ZwpVirtualKeyboardManagerV1>,
    should_stop: bool,
}

fn run_wayland_loop(
    cmd_rx: channel::Channel<BackendCmd>,
    events_tx: async_channel::Sender<BackendEvent>,
    mut ready_tx: Option<std::sync::mpsc::SyncSender<Result<(), BackendError>>>,
) -> Result<(), BackendError> {
    let conn =
        Connection::connect_to_env().map_err(|e| BackendError::Unavailable(e.to_string()))?;
    let mut event_queue: EventQueue<WaylandState> = conn.new_event_queue();
    let qh = event_queue.handle();

    let display = conn.display();
    let _registry = display.get_registry(&qh, ());

    let mut state = WaylandState {
        conn: conn.clone(),
        qh: qh.clone(),
        events_tx: events_tx.clone(),
        seat: None,
        ext_mgr: None,
        wlr_mgr: None,
        ext_dev: None,
        wlr_dev: None,
        ext_offers: HashMap::new(),
        wlr_offers: HashMap::new(),
        source_state: SourceState::default(),
        ext_source: None,
        wlr_source: None,
        toplevel_mgr: None,
        toplevels: ToplevelTracker::default(),
        vkbd_mgr: None,
        should_stop: false,
    };

    if let Err(err) = event_queue.roundtrip(&mut state) {
        if let Some(tx) = ready_tx.take() {
            let _ = tx.send(Err(BackendError::Unavailable(err.to_string())));
        }
        return Err(BackendError::Protocol(err.to_string()));
    }

    let Some(seat) = state.seat.clone() else {
        let err = BackendError::Unavailable("Wayland compositor exposed no wl_seat".into());
        if let Some(tx) = ready_tx.take() {
            let _ = tx.send(Err(BackendError::Unavailable(err.to_string())));
        }
        return Err(err);
    };

    if let Some(ext_mgr) = &state.ext_mgr {
        state.ext_dev = Some(ext_mgr.get_data_device(&seat, &qh, ()));
        info!("Wayland clipboard using ext-data-control-v1");
    } else if let Some(wlr_mgr) = &state.wlr_mgr {
        state.wlr_dev = Some(wlr_mgr.get_data_device(&seat, &qh, ()));
        info!("Wayland clipboard using zwlr-data-control-v1");
    } else {
        let err = BackendError::Unavailable(
            "compositor supports neither ext-data-control-v1 nor zwlr-data-control-v1".into(),
        );
        if let Some(tx) = ready_tx.take() {
            let _ = tx.send(Err(BackendError::Unavailable(err.to_string())));
        }
        return Err(err);
    }

    let _ = event_queue.roundtrip(&mut state);
    if let Some(tx) = ready_tx.take() {
        let _ = tx.send(Ok(()));
    }
    let _ = events_tx.try_send(BackendEvent::Available);

    let mut event_loop: EventLoop<WaylandState> =
        EventLoop::try_new().map_err(|e| BackendError::Protocol(e.to_string()))?;
    let handle = event_loop.handle();

    WaylandSource::new(conn, event_queue)
        .insert(handle.clone())
        .map_err(|e| BackendError::Protocol(e.to_string()))?;

    handle
        .insert_source(cmd_rx, |event, _, state| match event {
            ChannelEvent::Msg(cmd) => handle_cmd(state, cmd),
            ChannelEvent::Closed => state.should_stop = true,
        })
        .map_err(|e| BackendError::Protocol(e.to_string()))?;

    while !state.should_stop {
        event_loop
            .dispatch(None, &mut state)
            .map_err(|e| BackendError::Protocol(e.to_string()))?;
    }

    Ok(())
}

fn handle_cmd(state: &mut WaylandState, cmd: BackendCmd) {
    match cmd {
        BackendCmd::Set { content, reply } => {
            let mimes = {
                state.source_state.set_active(content);
                state.source_state.offered_mimes()
            };
            if let (Some(ext_mgr), Some(ext_dev)) = (&state.ext_mgr, &state.ext_dev) {
                let src = ext_mgr.create_data_source(&state.qh, ());
                for mime in mimes {
                    src.offer(mime.to_string());
                }
                ext_dev.set_selection(Some(&src));
                state.ext_source = Some(src);
            } else if let (Some(wlr_mgr), Some(wlr_dev)) = (&state.wlr_mgr, &state.wlr_dev) {
                let src = wlr_mgr.create_data_source(&state.qh, ());
                for mime in mimes {
                    src.offer(mime.to_string());
                }
                wlr_dev.set_selection(Some(&src));
                state.wlr_source = Some(src);
            } else {
                let _ = reply.try_send(Err(BackendError::Unavailable(
                    "no active data-control device".into(),
                )));
                return;
            }
            let res = state
                .conn
                .roundtrip()
                .map(|_| ())
                .map_err(|e| BackendError::Protocol(e.to_string()));
            let _ = reply.try_send(res);
        }
        BackendCmd::CaptureTarget { reply } => {
            let target = state.toplevels.capture_active();
            let _ = reply.try_send(target);
        }
        BackendCmd::IsFocused { target, reply } => {
            let focused = if state.toplevel_mgr.is_some() {
                state.toplevels.is_focused(&target)
            } else {
                true
            };
            let _ = reply.try_send(focused);
        }
        BackendCmd::Paste { target, key, reply } => {
            if state.toplevel_mgr.is_some() && !state.toplevels.is_focused(&target) {
                let _ = reply.try_send(Ok(PasteOutcome::TargetMismatch));
                return;
            }
            if let (Some(vkbd_mgr), Some(seat)) = (&state.vkbd_mgr, &state.seat) {
                let res = paste_via_virtual_keyboard(&state.conn, &state.qh, vkbd_mgr, seat, key);
                let _ = reply.try_send(res);
            } else {
                // Signal caller to fall back to KDE RemoteDesktop portal or copy+notify
                let _ = reply.try_send(Ok(PasteOutcome::Unsupported));
            }
        }
        BackendCmd::Shutdown => {
            state.should_stop = true;
        }
    }
}

impl Dispatch<WlRegistry, ()> for WaylandState {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_seat" if state.seat.is_none() => {
                    state.seat = Some(registry.bind::<WlSeat, _, _>(name, version.min(7), qh, ()));
                }
                "ext_data_control_manager_v1" if state.ext_mgr.is_none() => {
                    state.ext_mgr = Some(registry.bind::<ExtDataControlManagerV1, _, _>(
                        name,
                        version.min(1),
                        qh,
                        (),
                    ));
                }
                "zwlr_data_control_manager_v1" if state.wlr_mgr.is_none() => {
                    state.wlr_mgr = Some(registry.bind::<ZwlrDataControlManagerV1, _, _>(
                        name,
                        version.min(2),
                        qh,
                        (),
                    ));
                }
                "zwlr_foreign_toplevel_manager_v1" if state.toplevel_mgr.is_none() => {
                    state.toplevel_mgr = Some(registry.bind::<ZwlrForeignToplevelManagerV1, _, _>(
                        name,
                        version.min(3),
                        qh,
                        (),
                    ));
                }
                "zwp_virtual_keyboard_manager_v1" if state.vkbd_mgr.is_none() => {
                    state.vkbd_mgr = Some(registry.bind::<ZwpVirtualKeyboardManagerV1, _, _>(
                        name,
                        version.min(1),
                        qh,
                        (),
                    ));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WlSeat, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlManagerV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &ExtDataControlManagerV1,
        _: wayland_protocols::ext::data_control::v1::client::ext_data_control_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::DataOffer { id } => {
                state.ext_offers.insert(
                    id.id().protocol_id(),
                    Arc::new(Mutex::new(OfferCollector::default())),
                );
            }
            ext_data_control_device_v1::Event::Selection { id } => {
                let Some(offer) = id else { return };
                let oid = offer.id().protocol_id();
                let collector = state.ext_offers.remove(&oid);
                if state.source_state.active {
                    offer.destroy();
                    return;
                }
                if let Some(c) = collector {
                    let chosen = c.lock().ok().and_then(|g| g.pick_preferred());
                    if let Some((mime, is_image, max_bytes)) = chosen {
                        if let Ok((r_fd, w_fd)) = create_pipe() {
                            offer.receive(mime, as_borrowed_fd(&w_fd));
                            drop(w_fd);
                            spawn_pipe_reader(r_fd, is_image, max_bytes, state.events_tx.clone());
                        }
                    }
                }
                offer.destroy();
            }
            ext_data_control_device_v1::Event::Finished => {
                warn!("ext-data-control device finished");
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(WaylandState, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ())
    ]);
}

impl Dispatch<ExtDataControlOfferV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            if let Some(c) = state.ext_offers.get(&offer.id().protocol_id()) {
                if let Ok(mut g) = c.lock() {
                    g.push_mime(mime_type);
                }
            }
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                state.source_state.handle_send(&mime_type, fd);
            }
            ext_data_control_source_v1::Event::Cancelled => {
                state.source_state.cancel();
                state.ext_source = None;
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrDataControlManagerV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &ZwlrDataControlManagerV1,
        _: wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_device_v1::Event::DataOffer { id } => {
                state.wlr_offers.insert(
                    id.id().protocol_id(),
                    Arc::new(Mutex::new(OfferCollector::default())),
                );
            }
            zwlr_data_control_device_v1::Event::Selection { id } => {
                let Some(offer) = id else { return };
                let oid = offer.id().protocol_id();
                let collector = state.wlr_offers.remove(&oid);
                if state.source_state.active {
                    offer.destroy();
                    return;
                }
                if let Some(c) = collector {
                    let chosen = c.lock().ok().and_then(|g| g.pick_preferred());
                    if let Some((mime, is_image, max_bytes)) = chosen {
                        if let Ok((r_fd, w_fd)) = create_pipe() {
                            offer.receive(mime, as_borrowed_fd(&w_fd));
                            drop(w_fd);
                            spawn_pipe_reader(r_fd, is_image, max_bytes, state.events_tx.clone());
                        }
                    }
                }
                offer.destroy();
            }
            zwlr_data_control_device_v1::Event::Finished => {
                warn!("zwlr-data-control device finished");
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(WaylandState, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ())
    ]);
}

impl Dispatch<ZwlrDataControlOfferV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        offer: &ZwlrDataControlOfferV1,
        event: zwlr_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_data_control_offer_v1::Event::Offer { mime_type } = event {
            if let Some(c) = state.wlr_offers.get(&offer.id().protocol_id()) {
                if let Ok(mut g) = c.lock() {
                    g.push_mime(mime_type);
                }
            }
        }
    }
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &ZwlrDataControlSourceV1,
        event: zwlr_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_source_v1::Event::Send { mime_type, fd } => {
                state.source_state.handle_send(&mime_type, fd);
            }
            zwlr_data_control_source_v1::Event::Cancelled => {
                state.source_state.cancel();
                state.wlr_source = None;
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        _: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    wayland_client::event_created_child!(WaylandState, ZwlrForeignToplevelManagerV1, [
        zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ())
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let key = handle.id().protocol_id() as usize;
        match event {
            zwlr_foreign_toplevel_handle_v1::Event::AppId { app_id } => {
                let _ = state.toplevels.register(key);
                state.toplevels.set_app_id(key, app_id);
            }
            zwlr_foreign_toplevel_handle_v1::Event::State { state: raw } => {
                state.toplevels.set_states(key, &raw);
            }
            zwlr_foreign_toplevel_handle_v1::Event::Closed => {
                state.toplevels.remove(key);
                handle.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwpVirtualKeyboardManagerV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardManagerV1,
        _: self::vkbd::proto::zwp_virtual_keyboard_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpVirtualKeyboardV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardV1,
        _: self::vkbd::proto::zwp_virtual_keyboard_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
