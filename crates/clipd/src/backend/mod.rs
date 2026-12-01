// SPDX-License-Identifier: GPL-3.0-or-later

//! Clipboard and window-automation backend abstraction.

use clipd_core::PasteKey;
use thiserror::Error;

pub mod datactl;
pub mod detect;
pub mod gnome;
pub mod thread_handle;
pub mod x11;

/// Clipboard payload format preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipFormat {
    Text,
    Image,
}

/// Choose preferred clipboard format when a source offers text and/or PNG.
/// Text is preferred over image so rich editors (e.g. LibreOffice Calc) store text cleanly.
pub fn choose_format(has_text: bool, has_png: bool) -> Option<ClipFormat> {
    if has_text {
        Some(ClipFormat::Text)
    } else if has_png {
        Some(ClipFormat::Image)
    } else {
        None
    }
}

/// Clipboard payload transferred between backends and the core store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipContent {
    Text(String),
    Image { png: Vec<u8> },
}

/// Window application identifiers used to match terminal paste rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppIdentity {
    pub class: Option<String>,
    pub instance: Option<String>,
    pub app_id: Option<String>,
}

/// Platform-specific handle for the window that was active before the popup opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetId {
    X11Window(u32),
    MetaWindow(u64),
    WaylandToplevel(u64),
}

/// Captured target window metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub id: TargetId,
    pub app: AppIdentity,
}

/// Events emitted by a clipboard backend toward the application loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendEvent {
    Changed(ClipContent),
    Unavailable(String),
    Available,
}

/// Result of attempting to paste into a previously captured target window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteOutcome {
    Done,
    Unsupported,
    TargetMismatch,
}

/// Errors returned by backend operations.
#[derive(Debug, Error)]
pub enum BackendError {
    #[error("backend channel closed")]
    ChannelClosed,

    #[error("backend unavailable: {0}")]
    Unavailable(String),

    #[error("operation timed out")]
    Timeout,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("backend protocol error: {0}")]
    Protocol(String),
}

/// Active clipboard backend handle used by the main loop.
#[derive(Clone)]
pub enum Backend {
    X11(thread_handle::ThreadHandle),
    DataCtl(thread_handle::ThreadHandle),
    Gnome(gnome::GnomeBackend),
}

impl Backend {
    /// Set clipboard contents and wait until ownership/selection is acknowledged.
    pub async fn set(&self, content: ClipContent) -> Result<(), BackendError> {
        match self {
            Self::X11(handle) | Self::DataCtl(handle) => handle.set(content).await,
            Self::Gnome(gnome) => gnome.set(content).await,
        }
    }

    /// Capture the currently focused window before presenting the popup.
    pub async fn capture_target(&self) -> Option<Target> {
        match self {
            Self::X11(handle) | Self::DataCtl(handle) => handle.capture_target().await,
            Self::Gnome(gnome) => gnome.capture_target().await,
        }
    }

    /// Check whether `target` is currently focused.
    pub async fn is_focused(&self, target: &Target) -> bool {
        match self {
            Self::X11(handle) | Self::DataCtl(handle) => handle.is_focused(target.clone()).await,
            Self::Gnome(_) => true,
        }
    }

    /// Paste into `target` using `key`, verifying focus when supported.
    pub async fn paste(
        &self,
        target: &Target,
        key: PasteKey,
    ) -> Result<PasteOutcome, BackendError> {
        match self {
            Self::X11(handle) => handle.paste(target.clone(), key).await,
            Self::DataCtl(handle) => {
                let outcome = handle.paste(target.clone(), key).await?;
                if outcome == PasteOutcome::Unsupported {
                    datactl::portal_paste::paste_via_portal(key).await
                } else {
                    Ok(outcome)
                }
            }
            Self::Gnome(gnome) => gnome.paste(target, key).await,
        }
    }

    /// Ask the backend worker thread to shut down cleanly.
    pub fn shutdown(&self) {
        match self {
            Self::X11(handle) | Self::DataCtl(handle) => handle.shutdown(),
            Self::Gnome(gnome) => gnome.shutdown(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choose_format_prefers_text_over_png() {
        assert_eq!(choose_format(true, true), Some(ClipFormat::Text));
        assert_eq!(choose_format(false, true), Some(ClipFormat::Image));
        assert_eq!(choose_format(true, false), Some(ClipFormat::Text));
        assert_eq!(choose_format(false, false), None);
    }
}
