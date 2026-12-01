// SPDX-License-Identifier: GPL-3.0-or-later

//! X11 clipboard backend driven by `calloop` on a dedicated worker thread.

pub mod incr;
pub mod owner;
pub mod paste;
pub mod target;
pub mod watch;

use std::os::fd::AsFd;
use std::thread;
use std::time::Duration;

use calloop::channel::{self, Event as ChannelEvent};
use calloop::generic::Generic;
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction};
use log::{error, info};
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::{ConnectionExt as XFixesExt, SelectionEventMask};
use x11rb::protocol::xproto::{Atom, ConnectionExt, CreateWindowAux, EventMask, WindowClass};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use crate::backend::thread_handle::{BackendCmd, ThreadHandle};
use crate::backend::{BackendError, BackendEvent};

use self::owner::SelectionOwner;
use self::paste::send_paste;
use self::target::{capture_active_target, is_target_focused};
use self::watch::SelectionWatcher;

/// Interned X11 atoms used across watch, own, target capture, and paste.
#[derive(Debug, Clone, Copy)]
pub struct X11Atoms {
    pub clipboard: Atom,
    pub targets: Atom,
    pub utf8_string: Atom,
    pub image_png: Atom,
    pub incr: Atom,
    pub timestamp: Atom,
    pub clip_prop: Atom,
    pub net_active_window: Atom,
}

impl X11Atoms {
    pub fn intern<C: Connection>(conn: &C) -> Result<Self, BackendError> {
        let intern = |name: &[u8]| -> Result<Atom, BackendError> {
            Ok(conn
                .intern_atom(false, name)
                .map_err(|e| BackendError::Protocol(e.to_string()))?
                .reply()
                .map_err(|e| BackendError::Protocol(e.to_string()))?
                .atom)
        };
        Ok(Self {
            clipboard: intern(b"CLIPBOARD")?,
            targets: intern(b"TARGETS")?,
            utf8_string: intern(b"UTF8_STRING")?,
            image_png: intern(b"image/png")?,
            incr: intern(b"INCR")?,
            timestamp: intern(b"TIMESTAMP")?,
            clip_prop: intern(b"CLIPD_CLIPBOARD")?,
            net_active_window: intern(b"_NET_ACTIVE_WINDOW")?,
        })
    }
}

/// Spawn the dedicated X11 backend thread and return its async handle.
pub fn spawn(events_tx: async_channel::Sender<BackendEvent>) -> Result<ThreadHandle, BackendError> {
    let (cmd_tx, cmd_rx) = channel::channel::<BackendCmd>();
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), BackendError>>(1);

    thread::Builder::new()
        .name("clipd-x11".into())
        .spawn(move || {
            if let Err(err) = run_x11_loop(cmd_rx, events_tx.clone(), Some(ready_tx)) {
                error!("X11 backend exited with error: {err}");
                let _ = events_tx.try_send(BackendEvent::Unavailable(err.to_string()));
            }
        })
        .map_err(BackendError::Io)?;

    ready_rx.recv().map_err(|_| BackendError::ChannelClosed)??;

    Ok(ThreadHandle::new(cmd_tx))
}

struct X11LoopState {
    conn: RustConnection,
    root: u32,
    atoms: X11Atoms,
    watcher: SelectionWatcher,
    owner: SelectionOwner,
    timer_armed: bool,
    should_stop: bool,
}

fn run_x11_loop(
    cmd_rx: channel::Channel<BackendCmd>,
    events_tx: async_channel::Sender<BackendEvent>,
    mut ready_tx: Option<std::sync::mpsc::SyncSender<Result<(), BackendError>>>,
) -> Result<(), BackendError> {
    let init_res = (|| -> Result<(RustConnection, u32, u32, X11Atoms), BackendError> {
        let (conn, screen_num) =
            RustConnection::connect(None).map_err(|e| BackendError::Unavailable(e.to_string()))?;
        let root = conn.setup().roots[screen_num].root;
        let atoms = X11Atoms::intern(&conn)?;

        conn.xfixes_query_version(5, 0)
            .map_err(|e| BackendError::Protocol(e.to_string()))?
            .reply()
            .map_err(|e| BackendError::Protocol(e.to_string()))?;

        let own_window = conn
            .generate_id()
            .map_err(|e| BackendError::Protocol(e.to_string()))?;
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            own_window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .map_err(|e| BackendError::Protocol(e.to_string()))?;

        conn.xfixes_select_selection_input(
            own_window,
            atoms.clipboard,
            SelectionEventMask::SET_SELECTION_OWNER,
        )
        .map_err(|e| BackendError::Protocol(e.to_string()))?;
        conn.flush()
            .map_err(|e| BackendError::Protocol(e.to_string()))?;

        Ok((conn, root, own_window, atoms))
    })();

    let (conn, root, own_window, atoms) = match init_res {
        Ok(ok) => {
            if let Some(tx) = ready_tx.take() {
                let _ = tx.send(Ok(()));
            }
            ok
        }
        Err(err) => {
            if let Some(tx) = ready_tx.take() {
                let _ = tx.send(Err(BackendError::Unavailable(err.to_string())));
            }
            return Err(err);
        }
    };

    let _ = events_tx.try_send(BackendEvent::Available);
    info!("X11 clipboard backend ready");

    let mut state = X11LoopState {
        conn,
        root,
        atoms,
        watcher: SelectionWatcher::new(own_window, events_tx),
        owner: SelectionOwner::new(own_window),
        timer_armed: false,
        should_stop: false,
    };

    let mut event_loop: EventLoop<X11LoopState> =
        EventLoop::try_new().map_err(|e| BackendError::Protocol(e.to_string()))?;
    let handle = event_loop.handle();

    let x11_fd = state.conn.stream().as_fd().try_clone_to_owned()?;
    // SAFETY: `x11_fd` is owned by `Generic` and stays valid for the lifetime of the loop source.
    let x11_source = Generic::new(x11_fd, Interest::READ, Mode::Level);
    let timer_handle = handle.clone();
    handle
        .insert_source(x11_source, move |_, _, state| {
            drain_x11_events(state);
            maybe_arm_transfer_timer(&timer_handle, state);
            Ok(PostAction::Continue)
        })
        .map_err(|e| BackendError::Protocol(e.to_string()))?;

    handle
        .insert_source(cmd_rx, |event, _, state| match event {
            ChannelEvent::Msg(cmd) => handle_cmd(state, cmd),
            ChannelEvent::Closed => state.should_stop = true,
        })
        .map_err(|e| BackendError::Protocol(e.to_string()))?;

    while !state.should_stop {
        drain_x11_events(&mut state);
        maybe_arm_transfer_timer(&handle, &mut state);
        event_loop
            .dispatch(None, &mut state)
            .map_err(|e| BackendError::Protocol(e.to_string()))?;
    }

    Ok(())
}

fn maybe_arm_transfer_timer(handle: &LoopHandle<'_, X11LoopState>, state: &mut X11LoopState) {
    if state.timer_armed || (!state.watcher.is_active() && !state.owner.has_active_sends()) {
        return;
    }
    state.timer_armed = true;
    let _ = handle.insert_source(
        Timer::from_duration(Duration::from_millis(500)),
        |_, _, state| {
            state.watcher.check_timeout();
            state.owner.prune_expired();
            if state.watcher.is_active() || state.owner.has_active_sends() {
                TimeoutAction::ToDuration(Duration::from_millis(500))
            } else {
                state.timer_armed = false;
                TimeoutAction::Drop
            }
        },
    );
}

fn drain_x11_events(state: &mut X11LoopState) {
    loop {
        match state.conn.poll_for_event() {
            Ok(Some(ev)) => dispatch_x11_event(state, ev),
            Ok(None) => break,
            Err(err) => {
                error!("X11 connection error: {err}");
                state.should_stop = true;
                break;
            }
        }
    }
}

fn dispatch_x11_event(state: &mut X11LoopState, ev: Event) {
    match ev {
        Event::XfixesSelectionNotify(notify) => {
            state
                .watcher
                .on_xfixes_notify(&state.conn, &state.atoms, &notify);
        }
        Event::SelectionNotify(notify) => {
            state
                .watcher
                .on_selection_notify(&state.conn, &state.atoms, &notify);
        }
        Event::SelectionRequest(req) => {
            state
                .owner
                .handle_selection_request(&state.conn, &state.atoms, &req);
        }
        Event::SelectionClear(clear) => {
            if clear.selection == state.atoms.clipboard {
                state.owner.clear();
            }
        }
        Event::PropertyNotify(prop) => {
            state
                .watcher
                .on_property_notify(&state.conn, &state.atoms, &prop);
            state.owner.handle_property_notify(&state.conn, &prop);
        }
        Event::Error(err) => {
            log::debug!("X11 protocol error event: {err:?}");
        }
        _ => {}
    }
}

fn handle_cmd(state: &mut X11LoopState, cmd: BackendCmd) {
    match cmd {
        BackendCmd::Set { content, reply } => {
            let res = state
                .owner
                .set_selection(&state.conn, &state.atoms, content);
            let _ = reply.try_send(res);
        }
        BackendCmd::CaptureTarget { reply } => {
            let target =
                capture_active_target(&state.conn, state.root, state.atoms.net_active_window);
            let _ = reply.try_send(target);
        }
        BackendCmd::IsFocused { target, reply } => {
            let focused = is_target_focused(
                &state.conn,
                state.root,
                state.atoms.net_active_window,
                &target,
            );
            let _ = reply.try_send(focused);
        }
        BackendCmd::Paste { target, key, reply } => {
            let res = send_paste(
                &state.conn,
                state.root,
                state.atoms.net_active_window,
                &target,
                key,
            );
            let _ = reply.try_send(res);
        }
        BackendCmd::Shutdown => {
            state.should_stop = true;
        }
    }
}
