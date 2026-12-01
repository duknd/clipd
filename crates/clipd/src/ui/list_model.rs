// SPDX-License-Identifier: GPL-3.0-or-later

//! Paginated `gio::ListStore` backed by `StoreReader`.

use clipd_core::{search_items, ItemSummary, StoreReader};
use gtk4::gio;
use gtk4::prelude::*;

use super::clip_object::ClipObject;

pub const PAGE_SIZE: usize = 200;

/// Tab filter in the popup list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListTab {
    History,
    Pinned,
}

/// Manages paginated clipboard rows in a `gio::ListStore`.
pub struct ClipListModel {
    store: gio::ListStore,
    tab: ListTab,
    query: String,
    offset: usize,
    exhausted: bool,
}

impl ClipListModel {
    pub fn new() -> Self {
        Self {
            store: gio::ListStore::new::<ClipObject>(),
            tab: ListTab::History,
            query: String::new(),
            offset: 0,
            exhausted: false,
        }
    }

    pub fn store(&self) -> &gio::ListStore {
        &self.store
    }

    pub fn tab(&self) -> ListTab {
        self.tab
    }

    pub fn set_tab(&mut self, tab: ListTab, reader: &StoreReader) {
        self.tab = tab;
        self.reload(reader);
    }

    pub fn set_query(&mut self, query: String, reader: &StoreReader) {
        self.query = query;
        self.reload(reader);
    }

    /// Reset pagination and load the first page (`PAGE_SIZE` items).
    pub fn reload(&mut self, reader: &StoreReader) {
        self.offset = 0;
        self.exhausted = false;
        let items = self.fetch_page(reader, 0);
        self.offset = items.len();
        self.exhausted = items.len() < PAGE_SIZE;

        let objects: Vec<ClipObject> = items.into_iter().map(ClipObject::new).collect();
        self.store.splice(0, self.store.n_items(), &objects);
    }

    /// Append the next page if more items may exist.
    pub fn load_more(&mut self, reader: &StoreReader) {
        if self.exhausted {
            return;
        }
        let items = self.fetch_page(reader, self.offset);
        if items.is_empty() {
            self.exhausted = true;
            return;
        }
        self.offset += items.len();
        if items.len() < PAGE_SIZE {
            self.exhausted = true;
        }
        let objects: Vec<ClipObject> = items.into_iter().map(ClipObject::new).collect();
        self.store.splice(self.store.n_items(), 0, &objects);
    }

    fn fetch_page(&self, reader: &StoreReader, offset: usize) -> Vec<ItemSummary> {
        let trimmed = self.query.trim();
        let res = match (self.tab, trimmed.is_empty()) {
            (ListTab::History, true) => reader.list_recent(PAGE_SIZE, offset),
            (ListTab::Pinned, true) => reader.list_pinned(PAGE_SIZE, offset),
            (ListTab::History, false) => search_items(reader, trimmed, PAGE_SIZE, offset),
            (ListTab::Pinned, false) => search_items(reader, trimmed, PAGE_SIZE, offset)
                .map(|v| v.into_iter().filter(|i| i.pinned).collect()),
        };
        res.unwrap_or_default()
    }
}
