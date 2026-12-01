// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounded 64-entry LRU cache with background worker decoding for thumbnail `gdk::Texture`s.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::Picture;

pub const THUMB_CACHE_CAPACITY: usize = 64;

/// Asynchronous LRU texture cache for clipboard image thumbnails.
pub struct ThumbCache {
    capacity: usize,
    entries: HashMap<String, gdk::Texture>,
    order: VecDeque<String>,
    pending: HashMap<String, Vec<glib::WeakRef<Picture>>>,
    bound_keys: HashMap<usize, String>,
    req_tx: mpsc::Sender<(String, PathBuf)>,
}

impl ThumbCache {
    pub fn spawn(capacity: usize) -> Rc<RefCell<Self>> {
        let (req_tx, req_rx) = mpsc::channel::<(String, PathBuf)>();
        let (res_tx, res_rx) = async_channel::unbounded::<(String, Option<gdk::Texture>)>();

        std::thread::Builder::new()
            .name("clipd-thumb-loader".into())
            .spawn(move || {
                while let Ok((rel_path, full_path)) = req_rx.recv() {
                    let tex = gdk::Texture::from_filename(&full_path).ok();
                    if res_tx.send_blocking((rel_path, tex)).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn thumbnail loader thread");

        let cache = Rc::new(RefCell::new(Self {
            capacity,
            entries: HashMap::with_capacity(capacity),
            order: VecDeque::with_capacity(capacity),
            pending: HashMap::new(),
            bound_keys: HashMap::new(),
            req_tx,
        }));

        let cache_weak = Rc::downgrade(&cache);
        glib::MainContext::default().spawn_local(async move {
            while let Ok((rel_path, tex)) = res_rx.recv().await {
                let Some(cache) = cache_weak.upgrade() else {
                    break;
                };
                cache.borrow_mut().finish_load(&rel_path, tex);
            }
        });

        cache
    }

    /// Clear expected thumbnail key when a recycled row is bound to a non-image item.
    pub fn clear_binding(&mut self, picture: &Picture) {
        let id = picture.as_ptr() as usize;
        self.bound_keys.remove(&id);
        picture.set_paintable(None::<&gdk::Texture>);
        picture.set_visible(false);
    }

    /// Bind cached texture immediately, or schedule background load and update `picture` when ready.
    pub fn bind_or_load(&mut self, data_dir: &Path, rel_path: &str, picture: &Picture) {
        let id = picture.as_ptr() as usize;
        self.bound_keys.insert(id, rel_path.to_string());

        if let Some(tex) = self.entries.get(rel_path).cloned() {
            self.touch_order(rel_path);
            picture.set_paintable(Some(&tex));
            picture.set_visible(true);
            return;
        }

        picture.set_paintable(None::<&gdk::Texture>);
        picture.set_visible(false);

        let weak = picture.downgrade();
        let already_pending = self.pending.contains_key(rel_path);
        self.pending
            .entry(rel_path.to_string())
            .or_default()
            .push(weak);

        if !already_pending {
            let full = data_dir.join(rel_path);
            let _ = self.req_tx.send((rel_path.to_string(), full));
        }
    }

    fn finish_load(&mut self, rel_path: &str, tex: Option<gdk::Texture>) {
        let waiters = self.pending.remove(rel_path).unwrap_or_default();
        let Some(tex) = tex else {
            return;
        };
        self.insert(rel_path.to_string(), tex.clone());
        for weak in waiters {
            let Some(pic) = weak.upgrade() else {
                continue;
            };
            let id = pic.as_ptr() as usize;
            if self.bound_keys.get(&id).is_some_and(|k| k == rel_path) {
                pic.set_paintable(Some(&tex));
                pic.set_visible(true);
            }
        }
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
