// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounded, timeout-guarded pipe I/O for Wayland clipboard transfers.

use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::time::{Duration, Instant};

use crate::backend::BackendError;

/// Timeout for reading/writing a Wayland clipboard pipe.
pub const PIPE_TIMEOUT: Duration = Duration::from_secs(2);

/// Read up to `max_bytes` from `fd` within `timeout`, using `poll(2)` so stalled sources
/// cannot hang the worker indefinitely.
pub fn read_fd_bounded(
    fd: OwnedFd,
    max_bytes: usize,
    timeout: Duration,
) -> Result<Vec<u8>, BackendError> {
    set_nonblocking(fd.as_raw_fd())?;
    let mut file = std::fs::File::from(fd);
    let mut out = Vec::new();
    let mut buf = [0u8; 32 * 1024];
    let deadline = Instant::now() + timeout;

    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(BackendError::Timeout);
        }
        if !poll_fd(file.as_raw_fd(), libc::POLLIN, remaining)? {
            return Err(BackendError::Timeout);
        }

        match file.read(&mut buf) {
            Ok(0) => return Ok(out),
            Ok(n) => {
                if out.len().saturating_add(n) > max_bytes {
                    return Err(BackendError::Protocol(format!(
                        "Wayland pipe payload exceeded {max_bytes} bytes"
                    )));
                }
                out.extend_from_slice(&buf[..n]);
            }
            Err(err)
                if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::Interrupted =>
            {
                continue;
            }
            Err(err) => return Err(BackendError::Io(err)),
        }
    }
}

/// Write `bytes` to `fd` within `timeout`.
pub fn write_fd_all(fd: OwnedFd, bytes: &[u8], timeout: Duration) -> Result<(), BackendError> {
    set_nonblocking(fd.as_raw_fd())?;
    let mut file = std::fs::File::from(fd);
    let mut offset = 0usize;
    let deadline = Instant::now() + timeout;

    while offset < bytes.len() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(BackendError::Timeout);
        }
        if !poll_fd(file.as_raw_fd(), libc::POLLOUT, remaining)? {
            return Err(BackendError::Timeout);
        }

        match file.write(&bytes[offset..]) {
            Ok(0) => return Err(BackendError::Protocol("pipe closed during write".into())),
            Ok(n) => offset += n,
            Err(err)
                if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::Interrupted =>
            {
                continue;
            }
            Err(err) => return Err(BackendError::Io(err)),
        }
    }
    Ok(())
}

fn set_nonblocking(raw_fd: i32) -> Result<(), BackendError> {
    // SAFETY: `fcntl(F_GETFL/F_SETFL)` on a valid owned file descriptor.
    unsafe {
        let flags = libc::fcntl(raw_fd, libc::F_GETFL);
        if flags < 0 {
            return Err(BackendError::Io(std::io::Error::last_os_error()));
        }
        if libc::fcntl(raw_fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(BackendError::Io(std::io::Error::last_os_error()));
        }
    }
    Ok(())
}

fn poll_fd(raw_fd: i32, events: i16, timeout: Duration) -> Result<bool, BackendError> {
    let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    let mut pfd = libc::pollfd {
        fd: raw_fd,
        events,
        revents: 0,
    };
    // SAFETY: `pfd` points to a single valid `pollfd` struct.
    let rc = unsafe { libc::poll(&mut pfd, 1, ms) };
    if rc < 0 {
        let err = std::io::Error::last_os_error();
        if err.kind() == ErrorKind::Interrupted {
            return Ok(true);
        }
        return Err(BackendError::Io(err));
    }
    Ok(rc > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::FromRawFd;

    fn pipe_pair() -> (OwnedFd, OwnedFd) {
        let mut fds = [0i32; 2];
        // SAFETY: `pipe` initializes `fds` with two valid descriptors.
        let rc = unsafe { libc::pipe(fds.as_mut_ptr()) };
        assert_eq!(rc, 0);
        unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
    }

    #[test]
    fn reads_and_writes_pipe_within_bounds() {
        let (r, w) = pipe_pair();
        write_fd_all(w, b"hello wayland", PIPE_TIMEOUT).expect("write");
        let data = read_fd_bounded(r, 1024, PIPE_TIMEOUT).expect("read");
        assert_eq!(data, b"hello wayland");
    }

    #[test]
    fn aborts_when_payload_exceeds_limit() {
        let (r, w) = pipe_pair();
        write_fd_all(w, b"0123456789", PIPE_TIMEOUT).expect("write");
        let res = read_fd_bounded(r, 4, PIPE_TIMEOUT);
        assert!(res.is_err());
    }
}
