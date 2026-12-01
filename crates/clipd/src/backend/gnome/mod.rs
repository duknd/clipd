// SPDX-License-Identifier: GPL-3.0-or-later

//! GNOME Wayland clipboard backend talking to the authenticated Shell extension over D-Bus.

pub mod lifecycle;
pub mod proxy;
pub mod verify;

use std::cell::RefCell;
use std::rc::Rc;

use clipd_core::PasteKey;

use crate::backend::{BackendError, BackendEvent, ClipContent, PasteOutcome, Target, TargetId};

use self::lifecycle::watch_extension_lifecycle;
use self::proxy::GnomeProxy;

type UnwatchSlot = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;

/// Main-loop handle for the GNOME Shell extension bridge.
#[derive(Clone)]
pub struct GnomeBackend {
    proxy: Rc<RefCell<Option<GnomeProxy>>>,
    unwatch: UnwatchSlot,
}

impl GnomeBackend {
    pub fn start(events_tx: async_channel::Sender<BackendEvent>) -> Self {
        let proxy = Rc::new(RefCell::new(None));
        let unwatch = watch_extension_lifecycle(proxy.clone(), events_tx);
        Self {
            proxy,
            unwatch: Rc::new(RefCell::new(Some(unwatch))),
        }
    }

    pub async fn set(&self, content: ClipContent) -> Result<(), BackendError> {
        let Some(proxy) = self.proxy.borrow().clone() else {
            return Err(BackendError::Unavailable(
                "GNOME extension unavailable".into(),
            ));
        };
        proxy.set_content(content).await
    }

    pub async fn capture_target(&self) -> Option<Target> {
        let proxy = self.proxy.borrow().clone()?;
        proxy.capture_target().await
    }

    pub async fn paste(
        &self,
        target: &Target,
        key: PasteKey,
    ) -> Result<PasteOutcome, BackendError> {
        let Some(proxy) = self.proxy.borrow().clone() else {
            return Ok(PasteOutcome::Unsupported);
        };
        match target.id {
            TargetId::MetaWindow(win_id) => proxy.paste_into(win_id, key).await,
            _ => Ok(PasteOutcome::TargetMismatch),
        }
    }

    pub fn shutdown(&self) {
        if let Some(unwatch) = self.unwatch.borrow_mut().take() {
            unwatch();
        }
        *self.proxy.borrow_mut() = None;
    }
}
