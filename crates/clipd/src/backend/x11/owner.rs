// SPDX-License-Identifier: GPL-3.0-or-later

//! X11 CLIPBOARD selection ownership and SelectionRequest serving (including INCR).

use std::collections::HashMap;

use log::debug;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt, EventMask, PropMode,
    PropertyNotifyEvent, SelectionNotifyEvent, SelectionRequestEvent, Window,
    SELECTION_NOTIFY_EVENT,
};

use crate::backend::{BackendError, ClipContent};

use super::incr::{IncrSender, INCR_CHUNK_BYTES};
use super::X11Atoms;

/// Manages X11 `CLIPBOARD` ownership and serves `SelectionRequest`s from other clients.
pub struct SelectionOwner {
    own_window: Window,
    content: Option<ClipContent>,
    active_sends: HashMap<(Window, Atom), IncrSender>,
}

impl SelectionOwner {
    pub fn new(own_window: Window) -> Self {
        Self {
            own_window,
            content: None,
            active_sends: HashMap::new(),
        }
    }

    /// Take ownership of `CLIPBOARD` and verify via `GetSelectionOwner` before returning.
    pub fn set_selection<C: Connection>(
        &mut self,
        conn: &C,
        atoms: &X11Atoms,
        content: ClipContent,
    ) -> Result<(), BackendError> {
        self.content = Some(content);
        self.active_sends.clear();

        conn.set_selection_owner(self.own_window, atoms.clipboard, x11rb::CURRENT_TIME)
            .map_err(|e| BackendError::Protocol(e.to_string()))?;
        conn.flush()
            .map_err(|e| BackendError::Protocol(e.to_string()))?;

        let reply = conn
            .get_selection_owner(atoms.clipboard)
            .map_err(|e| BackendError::Protocol(e.to_string()))?
            .reply()
            .map_err(|e| BackendError::Protocol(e.to_string()))?;

        if reply.owner != self.own_window {
            return Err(BackendError::Protocol(
                "failed to acquire X11 CLIPBOARD ownership".into(),
            ));
        }
        Ok(())
    }

    /// Handle incoming `SelectionRequest` from another X11 client.
    pub fn handle_selection_request<C: Connection>(
        &mut self,
        conn: &C,
        atoms: &X11Atoms,
        req: &SelectionRequestEvent,
    ) {
        let prop = if req.property == Atom::from(AtomEnum::NONE) {
            req.target
        } else {
            req.property
        };

        let Some(content) = &self.content else {
            send_selection_notify(conn, req, Atom::from(AtomEnum::NONE));
            return;
        };

        if req.target == atoms.targets {
            let mut targets: Vec<u32> = vec![atoms.targets, atoms.timestamp];
            match content {
                ClipContent::Text(_) => {
                    targets.push(atoms.utf8_string);
                    targets.push(AtomEnum::STRING.into());
                }
                ClipContent::Image { .. } => {
                    targets.push(atoms.image_png);
                }
            }
            let bytes: Vec<u8> = targets.iter().flat_map(|a| a.to_ne_bytes()).collect();
            let ok = conn
                .change_property(
                    PropMode::REPLACE,
                    req.requestor,
                    prop,
                    AtomEnum::ATOM,
                    32,
                    targets.len() as u32,
                    &bytes,
                )
                .is_ok();
            send_selection_notify(
                conn,
                req,
                if ok { prop } else { Atom::from(AtomEnum::NONE) },
            );
            return;
        }

        if req.target == atoms.timestamp {
            let ts = x11rb::CURRENT_TIME.to_ne_bytes();
            let ok = conn
                .change_property(
                    PropMode::REPLACE,
                    req.requestor,
                    prop,
                    AtomEnum::INTEGER,
                    32,
                    1,
                    &ts,
                )
                .is_ok();
            send_selection_notify(
                conn,
                req,
                if ok { prop } else { Atom::from(AtomEnum::NONE) },
            );
            return;
        }

        let payload: Option<&[u8]> = match content {
            ClipContent::Text(s)
                if req.target == atoms.utf8_string
                    || req.target == Atom::from(AtomEnum::STRING) =>
            {
                Some(s.as_bytes())
            }
            ClipContent::Image { png } if req.target == atoms.image_png => Some(png.as_slice()),
            _ => None,
        };

        let Some(bytes) = payload else {
            debug!("refusing unsupported X11 selection target {}", req.target);
            send_selection_notify(conn, req, Atom::from(AtomEnum::NONE));
            return;
        };

        if bytes.len() > INCR_CHUNK_BYTES {
            let _ = conn.change_window_attributes(
                req.requestor,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            );
            let sender = IncrSender::new(req.requestor, prop, req.target, bytes.to_vec());
            if sender.start(conn, atoms.incr).is_ok() {
                self.active_sends.insert((req.requestor, prop), sender);
                send_selection_notify(conn, req, prop);
            } else {
                send_selection_notify(conn, req, Atom::from(AtomEnum::NONE));
            }
            return;
        }

        let ok = conn
            .change_property(
                PropMode::REPLACE,
                req.requestor,
                prop,
                req.target,
                8,
                bytes.len() as u32,
                bytes,
            )
            .is_ok();
        send_selection_notify(
            conn,
            req,
            if ok { prop } else { Atom::from(AtomEnum::NONE) },
        );
    }

    /// Advance active INCR sends when a requestor deletes the transfer property.
    pub fn handle_property_notify<C: Connection>(&mut self, conn: &C, ev: &PropertyNotifyEvent) {
        if ev.state != x11rb::protocol::xproto::Property::DELETE {
            return;
        }
        let key = (ev.window, ev.atom);
        let Some(mut sender) = self.active_sends.remove(&key) else {
            return;
        };
        match sender.write_next_chunk(conn) {
            Ok(true) => {}
            Ok(false) => {
                self.active_sends.insert(key, sender);
            }
            Err(err) => {
                debug!("INCR send aborted: {err}");
            }
        }
    }

    /// Drop any stalled INCR sends whose 2s deadline expired.
    pub fn prune_expired(&mut self) {
        self.active_sends.retain(|_, sender| !sender.is_expired());
    }

    /// Release owned clipboard payload when another X11 client takes selection ownership.
    pub fn clear(&mut self) {
        self.content = None;
        self.active_sends.clear();
    }

    pub fn has_active_sends(&self) -> bool {
        !self.active_sends.is_empty()
    }
}

fn send_selection_notify<C: Connection>(conn: &C, req: &SelectionRequestEvent, property: Atom) {
    let ev = SelectionNotifyEvent {
        response_type: SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: req.time,
        requestor: req.requestor,
        selection: req.selection,
        target: req.target,
        property,
    };
    let _ = conn.send_event(false, req.requestor, EventMask::NO_EVENT, ev);
    let _ = conn.flush();
}
