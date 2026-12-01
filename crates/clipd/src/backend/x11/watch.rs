// SPDX-License-Identifier: GPL-3.0-or-later

//! X11 CLIPBOARD watcher using XFixes with owner-based self-echo suppression and INCR timeout.

use std::time::Instant;

use clipd_core::limits::{MAX_IMAGE_BYTES, MAX_TEXT_BYTES};
use log::{debug, warn};
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::SelectionNotifyEvent as XFixesSelectionNotifyEvent;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt, Property, PropertyNotifyEvent, SelectionNotifyEvent, Window,
};

use crate::backend::{choose_format, BackendEvent, ClipContent, ClipFormat};

use super::incr::{is_incr_type, IncrReader, TRANSFER_TIMEOUT};
use super::X11Atoms;

#[derive(Debug)]
enum WatchState {
    Idle,
    WaitingTargets {
        deadline: Instant,
    },
    WaitingValue {
        is_image: bool,
        is_latin1: bool,
        max_bytes: usize,
        deadline: Instant,
    },
    ReadingIncr(IncrReader),
}

/// Watches X11 `CLIPBOARD` changes and emits `BackendEvent::Changed`.
pub struct SelectionWatcher {
    own_window: Window,
    state: WatchState,
    events_tx: async_channel::Sender<BackendEvent>,
}

impl SelectionWatcher {
    pub fn new(own_window: Window, events_tx: async_channel::Sender<BackendEvent>) -> Self {
        Self {
            own_window,
            state: WatchState::Idle,
            events_tx,
        }
    }

    /// React to `XFixesSelectionNotify`. Ignores events owned by `own_window` (self-echo).
    pub fn on_xfixes_notify<C: Connection>(
        &mut self,
        conn: &C,
        atoms: &X11Atoms,
        ev: &XFixesSelectionNotifyEvent,
    ) {
        if ev.selection != atoms.clipboard {
            return;
        }
        if ev.owner == self.own_window || ev.owner == x11rb::NONE {
            return;
        }

        self.state = WatchState::WaitingTargets {
            deadline: Instant::now() + TRANSFER_TIMEOUT,
        };
        let _ = conn.convert_selection(
            self.own_window,
            atoms.clipboard,
            atoms.targets,
            atoms.clip_prop,
            ev.timestamp,
        );
        let _ = conn.flush();
    }

    /// Handle `SelectionNotify` on `own_window`.
    pub fn on_selection_notify<C: Connection>(
        &mut self,
        conn: &C,
        atoms: &X11Atoms,
        ev: &SelectionNotifyEvent,
    ) {
        if ev.requestor != self.own_window || ev.selection != atoms.clipboard {
            return;
        }
        if ev.property == Atom::from(AtomEnum::NONE) {
            self.state = WatchState::Idle;
            return;
        }

        match &self.state {
            WatchState::WaitingTargets { .. } => {
                let Ok(cookie) =
                    conn.get_property(true, self.own_window, ev.property, AtomEnum::ATOM, 0, 1024)
                else {
                    self.state = WatchState::Idle;
                    return;
                };
                let Ok(reply) = cookie.reply() else {
                    self.state = WatchState::Idle;
                    return;
                };
                let offered: Vec<Atom> = reply
                    .value32()
                    .map(|iter| iter.collect())
                    .unwrap_or_default();

                let Some((chosen, is_image, max_bytes)) = pick_preferred_target(&offered, atoms)
                else {
                    debug!("X11 clipboard offered no supported target");
                    self.state = WatchState::Idle;
                    return;
                };

                self.state = WatchState::WaitingValue {
                    is_image,
                    is_latin1: chosen == Atom::from(AtomEnum::STRING),
                    max_bytes,
                    deadline: Instant::now() + TRANSFER_TIMEOUT,
                };
                let _ = conn.convert_selection(
                    self.own_window,
                    atoms.clipboard,
                    chosen,
                    atoms.clip_prop,
                    ev.time,
                );
                let _ = conn.flush();
            }
            WatchState::WaitingValue {
                is_image,
                is_latin1,
                max_bytes,
                ..
            } => {
                let is_image = *is_image;
                let is_latin1 = *is_latin1;
                let max_bytes = *max_bytes;

                let Ok(cookie) = conn.get_property(
                    true,
                    self.own_window,
                    ev.property,
                    AtomEnum::ANY,
                    0,
                    (max_bytes / 4) as u32 + 1,
                ) else {
                    self.state = WatchState::Idle;
                    return;
                };
                let Ok(reply) = cookie.reply() else {
                    self.state = WatchState::Idle;
                    return;
                };

                if is_incr_type(reply.type_, atoms.incr) {
                    self.state =
                        WatchState::ReadingIncr(IncrReader::new(is_image, is_latin1, max_bytes));
                    return;
                }

                self.state = WatchState::Idle;
                if reply.value.len() > max_bytes {
                    warn!("ignoring X11 clipboard item exceeding {max_bytes} bytes");
                    return;
                }
                if let Some(content) = decode_payload(reply.value, is_image, is_latin1) {
                    let _ = self.events_tx.try_send(BackendEvent::Changed(content));
                }
            }
            _ => {}
        }
    }

    /// Handle `PropertyNotify(NEW_VALUE)` on `own_window` while reading an `INCR` transfer.
    pub fn on_property_notify<C: Connection>(
        &mut self,
        conn: &C,
        atoms: &X11Atoms,
        ev: &PropertyNotifyEvent,
    ) {
        if ev.window != self.own_window
            || ev.atom != atoms.clip_prop
            || ev.state != Property::NEW_VALUE
        {
            return;
        }
        if !matches!(self.state, WatchState::ReadingIncr(_)) {
            return;
        }
        let WatchState::ReadingIncr(mut reader) =
            std::mem::replace(&mut self.state, WatchState::Idle)
        else {
            return;
        };

        let Ok(cookie) = conn.get_property(
            true,
            self.own_window,
            atoms.clip_prop,
            AtomEnum::ANY,
            0,
            (reader.max_bytes / 4) as u32 + 1,
        ) else {
            return;
        };
        let Ok(reply) = cookie.reply() else {
            return;
        };

        if reply.value.is_empty() {
            match reader.finish() {
                Ok(content) => {
                    let _ = self.events_tx.try_send(BackendEvent::Changed(content));
                }
                Err(err) => debug!("failed to finalize X11 INCR payload: {err}"),
            }
            return;
        }

        if let Err(err) = reader.push_chunk(&reply.value) {
            warn!("aborting X11 INCR read: {err}");
            return;
        }
        self.state = WatchState::ReadingIncr(reader);
    }

    /// Abort any stalled read whose 2s deadline has elapsed.
    pub fn check_timeout(&mut self) {
        let now = Instant::now();
        let expired = match &self.state {
            WatchState::Idle => false,
            WatchState::WaitingTargets { deadline } | WatchState::WaitingValue { deadline, .. } => {
                now > *deadline
            }
            WatchState::ReadingIncr(reader) => reader.is_expired(),
        };
        if expired {
            warn!("X11 clipboard read timed out after 2s; resetting watcher");
            self.state = WatchState::Idle;
        }
    }

    pub fn is_active(&self) -> bool {
        !matches!(self.state, WatchState::Idle)
    }
}

fn pick_preferred_target(offered: &[Atom], atoms: &X11Atoms) -> Option<(Atom, bool, usize)> {
    let text_atom = if offered.contains(&atoms.utf8_string) {
        Some(atoms.utf8_string)
    } else if offered.contains(&Atom::from(AtomEnum::STRING)) {
        Some(Atom::from(AtomEnum::STRING))
    } else {
        None
    };
    let has_png = offered.contains(&atoms.image_png);

    match choose_format(text_atom.is_some(), has_png)? {
        ClipFormat::Text => Some((text_atom?, false, MAX_TEXT_BYTES)),
        ClipFormat::Image => Some((atoms.image_png, true, MAX_IMAGE_BYTES)),
    }
}

fn decode_payload(bytes: Vec<u8>, is_image: bool, is_latin1: bool) -> Option<ClipContent> {
    if is_image {
        Some(ClipContent::Image { png: bytes })
    } else if is_latin1 {
        let s: String = bytes.into_iter().map(char::from).collect();
        if s.is_empty() {
            None
        } else {
            Some(ClipContent::Text(s))
        }
    } else {
        match String::from_utf8(bytes) {
            Ok(s) if !s.is_empty() => Some(ClipContent::Text(s)),
            Ok(_) => None,
            Err(err) => {
                debug!("ignoring non-UTF8 clipboard text: {err}");
                None
            }
        }
    }
}
