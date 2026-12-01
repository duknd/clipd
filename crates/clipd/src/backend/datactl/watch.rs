// SPDX-License-Identifier: GPL-3.0-or-later

//! Shared offer-collection and bounded worker pipe reading for ext/wlr data-control.

use std::os::fd::{BorrowedFd, FromRawFd, OwnedFd};
use std::thread;

use clipd_core::limits::{MAX_IMAGE_BYTES, MAX_TEXT_BYTES};
use log::{debug, warn};

use crate::backend::{choose_format, BackendError, BackendEvent, ClipContent, ClipFormat};

use super::pipe_io::{read_fd_bounded, PIPE_TIMEOUT};

/// Collects offered MIME types for a single data-control offer before `Selection` arrives.
#[derive(Debug, Default)]
pub struct OfferCollector {
    pub mimes: Vec<String>,
}

impl OfferCollector {
    pub fn push_mime(&mut self, mime: String) {
        if !self.mimes.iter().any(|m| m == &mime) {
            self.mimes.push(mime);
        }
    }

    pub fn pick_preferred(&self) -> Option<(String, bool, usize)> {
        let text_mime = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"]
            .into_iter()
            .find(|c| self.mimes.iter().any(|m| m == c));
        let has_png = self.mimes.iter().any(|m| m == "image/png");

        match choose_format(text_mime.is_some(), has_png)? {
            ClipFormat::Text => Some((text_mime?.into(), false, MAX_TEXT_BYTES)),
            ClipFormat::Image => Some(("image/png".into(), true, MAX_IMAGE_BYTES)),
        }
    }
}

/// Create a CLOEXEC OS pipe pair `(read_end, write_end)`.
pub fn create_pipe() -> Result<(OwnedFd, OwnedFd), BackendError> {
    let mut fds = [0i32; 2];
    // SAFETY: `pipe2` initializes `fds` with two valid CLOEXEC descriptors.
    let rc = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
    if rc < 0 {
        return Err(BackendError::Io(std::io::Error::last_os_error()));
    }
    // SAFETY: `fds` are newly created owned descriptors.
    unsafe { Ok((OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]))) }
}

/// Spawn a short-lived worker thread to read `read_fd` off the Wayland dispatch thread.
pub fn spawn_pipe_reader(
    read_fd: OwnedFd,
    is_image: bool,
    max_bytes: usize,
    events_tx: async_channel::Sender<BackendEvent>,
) {
    thread::Builder::new()
        .name("clipd-wl-read".into())
        .spawn(
            move || match read_fd_bounded(read_fd, max_bytes, PIPE_TIMEOUT) {
                Ok(bytes) => {
                    if is_image {
                        if !bytes.is_empty() {
                            let _ = events_tx
                                .try_send(BackendEvent::Changed(ClipContent::Image { png: bytes }));
                        }
                    } else {
                        match String::from_utf8(bytes) {
                            Ok(s) if !s.is_empty() => {
                                let _ =
                                    events_tx.try_send(BackendEvent::Changed(ClipContent::Text(s)));
                            }
                            Ok(_) => {}
                            Err(err) => debug!("ignoring non-UTF8 Wayland clipboard text: {err}"),
                        }
                    }
                }
                Err(err) => warn!("Wayland clipboard read aborted: {err}"),
            },
        )
        .ok();
}

/// Helper to borrow an `OwnedFd` for Wayland `receive` requests.
pub fn as_borrowed_fd(fd: &OwnedFd) -> BorrowedFd<'_> {
    // SAFETY: `fd` is owned and lives for the duration of the borrow.
    unsafe { BorrowedFd::borrow_raw(std::os::fd::AsRawFd::as_raw_fd(fd)) }
}
