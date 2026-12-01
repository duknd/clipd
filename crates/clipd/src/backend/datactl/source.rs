// SPDX-License-Identifier: GPL-3.0-or-later

//! Generation-tracked data-control source state to prevent stale `Cancelled` races.

use std::os::fd::OwnedFd;
use std::thread;

use log::debug;

use crate::backend::ClipContent;

use super::pipe_io::{write_fd_all, PIPE_TIMEOUT};

/// Holds the active clipboard payload owned by `clipd` with a monotonic generation ID.
#[derive(Debug, Default)]
pub struct SourceState {
    pub active: bool,
    pub generation: u64,
    pub content: Option<ClipContent>,
}

impl SourceState {
    /// Activate a new clipboard payload and return its monotonic generation ID.
    pub fn set_active(&mut self, content: ClipContent) -> u64 {
        self.generation = self.generation.wrapping_add(1).max(1);
        self.active = true;
        self.content = Some(content);
        self.generation
    }

    /// Clear active state only if `gen` matches the current generation (ignores stale sources).
    pub fn cancel_if_matches(&mut self, gen: u64) -> bool {
        if gen == self.generation {
            self.active = false;
            self.content = None;
            true
        } else {
            false
        }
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

    /// Spawn a worker thread to write the requested MIME payload into `fd` if `gen` is current.
    pub fn handle_send(&self, gen: u64, mime: &str, fd: OwnedFd) {
        if gen != self.generation {
            return;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_cancel_does_not_clear_newer_source() {
        let mut state = SourceState::default();
        let gen_a = state.set_active(ClipContent::Text("A".into()));
        let gen_b = state.set_active(ClipContent::Text("B".into()));

        assert!(!state.cancel_if_matches(gen_a));
        assert!(state.active);
        assert_eq!(state.content, Some(ClipContent::Text("B".into())));

        assert!(state.cancel_if_matches(gen_b));
        assert!(!state.active);
        assert!(state.content.is_none());
    }
}
