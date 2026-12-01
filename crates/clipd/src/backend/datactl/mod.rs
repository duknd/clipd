// SPDX-License-Identifier: GPL-3.0-or-later

//! Wayland data-control backend (`ext-data-control-v1` primary, `zwlr-data-control-v1` fallback).

mod dispatch_ext;
mod dispatch_wlr;
pub mod pipe_io;
pub mod portal_paste;
mod registry;
pub mod source;
pub mod toplevel;
pub mod vkbd;
pub mod watch;

use std::collections::HashMap;
use std::os::fd::BorrowedFd;
use std::sync::{Arc, Mutex};
use std::thread;

use calloop::channel::{self, Event as ChannelEvent};
use calloop::EventLoop;
use calloop_wayland_source::WaylandSource;
use log::{error, info};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, EventQueue, QueueHandle};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_source_v1::ExtDataControlSourceV1,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_source_v1::ZwlrDataControlSourceV1,
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1;

use crate::backend::thread_handle::{BackendCmd, ThreadHandle};
use crate::backend::{BackendError, BackendEvent, PasteOutcome};

use self::source::SourceState;
use self::toplevel::ToplevelTracker;
use self::vkbd::paste_via_virtual_keyboard;
use self::vkbd::proto::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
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

pub(super) struct WaylandState {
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

pub(super) fn handle_selection_offer(
    state: &WaylandState,
    collector: Option<Arc<Mutex<OfferCollector>>>,
    receive: impl FnOnce(String, BorrowedFd<'_>),
) {
    if state.source_state.active {
        return;
    }
    let Some(c) = collector else { return };
    let chosen = c.lock().ok().and_then(|g| g.pick_preferred());
    if let Some((mime, is_image, max_bytes)) = chosen {
        if let Ok((r_fd, w_fd)) = create_pipe() {
            receive(mime, as_borrowed_fd(&w_fd));
            drop(w_fd);
            spawn_pipe_reader(r_fd, is_image, max_bytes, state.events_tx.clone());
        }
    }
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
            let gen = state.source_state.set_active(content);
            let mimes = state.source_state.offered_mimes();
            if let (Some(ext_mgr), Some(ext_dev)) = (&state.ext_mgr, &state.ext_dev) {
                let src = ext_mgr.create_data_source(&state.qh, gen);
                for mime in mimes {
                    src.offer(mime.to_string());
                }
                ext_dev.set_selection(Some(&src));
                state.ext_source = Some(src);
            } else if let (Some(wlr_mgr), Some(wlr_dev)) = (&state.wlr_mgr, &state.wlr_dev) {
                let src = wlr_mgr.create_data_source(&state.qh, gen);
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
                let _ = reply.try_send(Ok(PasteOutcome::Unsupported));
            }
        }
        BackendCmd::Shutdown => {
            state.should_stop = true;
        }
    }
}
