// SPDX-License-Identifier: GPL-3.0-or-later

//! Data-control source state for serving clipboard requests on a worker thread.

use std::os::fd::OwnedFd;
use std::thread;

use log::debug;

use crate::backend::ClipContent;

use super::pipe_io::{write_fd_all, PIPE_TIMEOUT};

/// Holds the active clipboard payload owned by `clipd`.
#[derive(Debug, Default)]
pub struct SourceState {
    pub active: bool,
    pub content: Option<ClipContent>,
}

impl SourceState {
    pub fn set_active(&mut self, content: ClipContent) {
        self.active = true;
        self.content = Some(content);
    }

    pub fn cancel(&mut self) {
        self.active = false;
        self.content = None;
    }

    /// Offered MIME strings for the current content.
    pub fn offered_mimes(&self) -> Vec<&'static str> {
        match &self.content {
            Some(ClipContent::Text(_)) => {
                vec!["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"]
            }
            Some(ClipContent::Image { .. }) => vec!["image/png"],
            None => Vec::new(),
        }
    }

    /// Spawn a worker thread to write the requested MIME payload into `fd`.
    pub fn handle_send(&self, mime: &str, fd: OwnedFd) {
        let Some(content) = &self.content else {
            return;
        };
        let bytes: Option<Vec<u8>> = match content {
            ClipContent::Text(s)
                if matches!(
                    mime,
                    "text/plain;charset=utf-8" | "UTF8_STRING" | "text/plain"
                ) =>
            {
                Some(s.as_bytes().to_vec())
            }
            ClipContent::Image { png } if mime == "image/png" => Some(png.clone()),
            _ => None,
        };
        let Some(payload) = bytes else {
            debug!("ignoring unsupported Wayland send mime: {mime}");
            return;
        };

        thread::Builder::new()
            .name("clipd-wl-write".into())
            .spawn(move || {
                if let Err(err) = write_fd_all(fd, &payload, PIPE_TIMEOUT) {
                    debug!("Wayland clipboard write failed: {err}");
                }
            })
            .ok();
    }
}
