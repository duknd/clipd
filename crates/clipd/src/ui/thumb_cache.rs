// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounded 64-entry LRU cache for thumbnail `gdk::Texture`s.

use std::collections::{HashMap, VecDeque};
use std::path::Path;

use gtk4::gdk;

pub const THUMB_CACHE_CAPACITY: usize = 64;

/// In-memory LRU texture cache for clipboard image thumbnails.
pub struct ThumbCache {
    capacity: usize,
    entries: HashMap<String, gdk::Texture>,
    order: VecDeque<String>,
}

impl ThumbCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: HashMap::with_capacity(capacity),
            order: VecDeque::with_capacity(capacity),
        }
    }

    /// Look up or decode a thumbnail texture from `data_dir.join(rel_path)`.
    pub fn get_or_load(&mut self, data_dir: &Path, rel_path: &str) -> Option<gdk::Texture> {
        if let Some(tex) = self.entries.get(rel_path).cloned() {
            self.touch_order(rel_path);
            return Some(tex);
        }

        let full = data_dir.join(rel_path);
        let tex = gdk::Texture::from_filename(&full).ok()?;
        self.insert(rel_path.to_string(), tex.clone());
        Some(tex)
    }

    fn insert(&mut self, key: String, tex: gdk::Texture) {
        if self.entries.contains_key(&key) {
            self.touch_order(&key);
            self.entries.insert(key, tex);
            return;
        }
        if self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, tex);
    }

    fn touch_order(&mut self, key: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            if let Some(item) = self.order.remove(pos) {
                self.order.push_back(item);
            }
        }
    }
}
