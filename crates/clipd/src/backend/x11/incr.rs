// SPDX-License-Identifier: GPL-3.0-or-later

//! X11 incremental (INCR) selection transfer reader and sender with size/time bounds.

use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, PropMode, Window};

use crate::backend::{BackendError, ClipContent};

/// Timeout for any single INCR transfer before aborting.
pub const TRANSFER_TIMEOUT: Duration = Duration::from_secs(2);

/// Maximum chunk size written per INCR step (256 KiB, well below typical max-request-size).
pub const INCR_CHUNK_BYTES: usize = 256 * 1024;

/// State for receiving an `INCR` selection transfer from another X11 client.
#[derive(Debug)]
pub struct IncrReader {
    pub is_image: bool,
    pub is_latin1: bool,
    pub max_bytes: usize,
    pub deadline: Instant,
    pub buf: Vec<u8>,
}

impl IncrReader {
    pub fn new(is_image: bool, is_latin1: bool, max_bytes: usize) -> Self {
        Self {
            is_image,
            is_latin1,
            max_bytes,
            deadline: Instant::now() + TRANSFER_TIMEOUT,
            buf: Vec::new(),
        }
    }

    pub fn is_expired(&self) -> bool {
        Instant::now() > self.deadline
    }

    /// Append a chunk; returns `Err` if the payload exceeds `max_bytes`.
    pub fn push_chunk(&mut self, chunk: &[u8]) -> Result<(), BackendError> {
        if self.buf.len().saturating_add(chunk.len()) > self.max_bytes {
            return Err(BackendError::Protocol(format!(
                "INCR payload exceeded {} bytes limit",
                self.max_bytes
            )));
        }
        self.buf.extend_from_slice(chunk);
        self.deadline = Instant::now() + TRANSFER_TIMEOUT;
        Ok(())
    }

    pub fn finish(self) -> Result<ClipContent, BackendError> {
        if self.is_image {
            Ok(ClipContent::Image { png: self.buf })
        } else if self.is_latin1 {
            Ok(ClipContent::Text(
                self.buf.into_iter().map(char::from).collect(),
            ))
        } else {
            let text = String::from_utf8(self.buf)
                .map_err(|e| BackendError::Protocol(format!("invalid UTF-8 selection: {e}")))?;
            Ok(ClipContent::Text(text))
        }
    }
}

/// State for serving an `INCR` selection transfer to a requesting X11 client.
#[derive(Debug)]
pub struct IncrSender {
    pub requestor: Window,
    pub property: Atom,
    pub target: Atom,
    pub data: Vec<u8>,
    pub offset: usize,
    pub deadline: Instant,
}

impl IncrSender {
    pub fn new(requestor: Window, property: Atom, target: Atom, data: Vec<u8>) -> Self {
        Self {
            requestor,
            property,
            target,
            data,
            offset: 0,
            deadline: Instant::now() + TRANSFER_TIMEOUT,
        }
    }

    pub fn is_expired(&self) -> bool {
        Instant::now() > self.deadline
    }

    /// Write the next chunk to `requestor.property`. Returns `true` when transfer is complete.
    pub fn write_next_chunk<C: Connection>(&mut self, conn: &C) -> Result<bool, BackendError> {
        if self.offset >= self.data.len() {
            conn.change_property(
                PropMode::REPLACE,
                self.requestor,
                self.property,
                self.target,
                8,
                0,
                &[],
            )
            .map_err(|e| BackendError::Protocol(e.to_string()))?;
            let _ = conn.flush();
            return Ok(true);
        }

        let end = (self.offset + INCR_CHUNK_BYTES).min(self.data.len());
        let slice = &self.data[self.offset..end];
        conn.change_property(
            PropMode::REPLACE,
            self.requestor,
            self.property,
            self.target,
            8,
            slice.len() as u32,
            slice,
        )
        .map_err(|e| BackendError::Protocol(e.to_string()))?;
        let _ = conn.flush();
        self.offset = end;
        self.deadline = Instant::now() + TRANSFER_TIMEOUT;
        Ok(false)
    }

    /// Send initial `INCR` property value (4-byte total length).
    pub fn start<C: Connection>(&self, conn: &C, incr_atom: Atom) -> Result<(), BackendError> {
        let len_bytes = (self.data.len() as u32).to_ne_bytes();
        conn.change_property(
            PropMode::REPLACE,
            self.requestor,
            self.property,
            incr_atom,
            32,
            1,
            &len_bytes,
        )
        .map_err(|e| BackendError::Protocol(e.to_string()))?;
        let _ = conn.flush();
        Ok(())
    }
}

/// Convert `INCR` property atom type helper.
pub fn is_incr_type(prop_type: Atom, incr_atom: Atom) -> bool {
    prop_type == incr_atom && prop_type != Atom::from(AtomEnum::NONE)
}
