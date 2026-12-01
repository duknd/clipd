// SPDX-License-Identifier: GPL-3.0-or-later

//! Active toplevel tracking via `zwlr_foreign_toplevel_management_v1`.

use std::collections::HashMap;

use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1::State as ToplevelState;

use crate::backend::{AppIdentity, Target, TargetId};

#[derive(Debug, Default, Clone)]
pub struct ToplevelEntry {
    pub app_id: Option<String>,
    pub activated: bool,
}

/// Tracks open wlroots toplevels and identifies the currently activated one.
#[derive(Debug, Default)]
pub struct ToplevelTracker {
    next_id: u64,
    by_ptr: HashMap<usize, u64>,
    entries: HashMap<u64, ToplevelEntry>,
}

impl ToplevelTracker {
    pub fn register(&mut self, handle_key: usize) -> u64 {
        if let Some(&existing) = self.by_ptr.get(&handle_key) {
            return existing;
        }
        let id = self.next_id.wrapping_add(1).max(1);
        self.next_id = id;
        self.by_ptr.insert(handle_key, id);
        self.entries.insert(id, ToplevelEntry::default());
        id
    }

    pub fn set_app_id(&mut self, handle_key: usize, app_id: String) {
        if let Some(&id) = self.by_ptr.get(&handle_key) {
            if let Some(entry) = self.entries.get_mut(&id) {
                entry.app_id = if app_id.trim().is_empty() {
                    None
                } else {
                    Some(app_id)
                };
            }
        }
    }

    pub fn set_states(&mut self, handle_key: usize, raw_states: &[u8]) {
        let activated = raw_states.chunks_exact(4).any(|chunk| {
            let val = u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            val == u32::from(ToplevelState::Activated)
        });
        if let Some(&id) = self.by_ptr.get(&handle_key) {
            if let Some(entry) = self.entries.get_mut(&id) {
                entry.activated = activated;
            }
        }
    }

    pub fn remove(&mut self, handle_key: usize) {
        if let Some(id) = self.by_ptr.remove(&handle_key) {
            self.entries.remove(&id);
        }
    }

    /// Return the currently activated toplevel as a `Target`.
    pub fn capture_active(&self) -> Option<Target> {
        self.entries.iter().find_map(|(&id, entry)| {
            if entry.activated {
                Some(Target {
                    id: TargetId::WaylandToplevel(id),
                    app: AppIdentity {
                        class: None,
                        instance: None,
                        app_id: entry.app_id.clone(),
                    },
                })
            } else {
                None
            }
        })
    }

    pub fn is_focused(&self, target: &Target) -> bool {
        match target.id {
            TargetId::WaylandToplevel(id) => self.entries.get(&id).is_some_and(|e| e.activated),
            _ => false,
        }
    }
}
