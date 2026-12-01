// SPDX-License-Identifier: GPL-3.0-or-later

//! Async command/reply channel bridging the main loop and dedicated calloop backend threads.

use clipd_core::PasteKey;

use super::{BackendError, ClipContent, PasteOutcome, Target};

pub(crate) type Reply<T> = async_channel::Sender<T>;

/// Commands sent from the main loop to a dedicated backend calloop thread.
pub enum BackendCmd {
    Set {
        content: ClipContent,
        reply: Reply<Result<(), BackendError>>,
    },
    CaptureTarget {
        reply: Reply<Option<Target>>,
    },
    IsFocused {
        target: Target,
        reply: Reply<bool>,
    },
    Paste {
        target: Target,
        key: PasteKey,
        reply: Reply<Result<PasteOutcome, BackendError>>,
    },
    Shutdown,
}

/// Cloneable async handle to a backend worker thread driven by `calloop`.
#[derive(Clone)]
pub struct ThreadHandle {
    tx: calloop::channel::Sender<BackendCmd>,
}

impl ThreadHandle {
    pub fn new(tx: calloop::channel::Sender<BackendCmd>) -> Self {
        Self { tx }
    }

    pub async fn set(&self, content: ClipContent) -> Result<(), BackendError> {
        let (reply, rx) = async_channel::bounded(1);
        self.tx
            .send(BackendCmd::Set { content, reply })
            .map_err(|_| BackendError::ChannelClosed)?;
        rx.recv().await.map_err(|_| BackendError::ChannelClosed)?
    }

    pub async fn capture_target(&self) -> Option<Target> {
        let (reply, rx) = async_channel::bounded(1);
        self.tx.send(BackendCmd::CaptureTarget { reply }).ok()?;
        rx.recv().await.ok().flatten()
    }

    pub async fn is_focused(&self, target: Target) -> bool {
        let (reply, rx) = async_channel::bounded(1);
        if self
            .tx
            .send(BackendCmd::IsFocused { target, reply })
            .is_err()
        {
            return false;
        }
        rx.recv().await.unwrap_or(false)
    }

    pub async fn paste(&self, target: Target, key: PasteKey) -> Result<PasteOutcome, BackendError> {
        let (reply, rx) = async_channel::bounded(1);
        self.tx
            .send(BackendCmd::Paste { target, key, reply })
            .map_err(|_| BackendError::ChannelClosed)?;
        rx.recv().await.map_err(|_| BackendError::ChannelClosed)?
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(BackendCmd::Shutdown);
    }
}
