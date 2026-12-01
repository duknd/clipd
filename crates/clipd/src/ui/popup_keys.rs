// SPDX-License-Identifier: GPL-3.0-or-later

//! Keyboard navigation and item action controller for `PopupWindow`.

use std::cell::RefCell;
use std::rc::Rc;

use clipd_core::{ItemSummary, StoreReader};
use gtk4::gdk::{Key, ModifierType};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    ApplicationWindow, EventControllerKey, PropagationPhase, ScrolledWindow, SearchEntry,
    SingleSelection, ToggleButton,
};

use crate::backend::Target;
use crate::ingest::WriterHandle;

use super::clip_object::ClipObject;
use super::list_model::ClipListModel;
use super::should_delete_item;

pub type OnSelectCallback = Rc<dyn Fn(ItemSummary, Option<Target>, bool)>;

#[allow(clippy::too_many_arguments)]
pub fn attach_key_controller(
    window: &ApplicationWindow,
    search_entry: &SearchEntry,
    scroller: &ScrolledWindow,
    model: &Rc<RefCell<ClipListModel>>,
    reader: &Rc<StoreReader>,
    selection: &SingleSelection,
    current_target: &Rc<RefCell<Option<Target>>>,
    on_select: &OnSelectCallback,
    writer: &WriterHandle,
    reload_cb: &Rc<dyn Fn()>,
    tab_history: &ToggleButton,
    tab_pinned: &ToggleButton,
) {
    let key_ctrl = EventControllerKey::new();
    key_ctrl.set_propagation_phase(PropagationPhase::Capture);

    let window_weak = window.downgrade();
    let search_entry = search_entry.clone();
    let scroller = scroller.clone();
    let model = model.clone();
    let reader = reader.clone();
    let selection = selection.clone();
    let current_target = current_target.clone();
    let on_select = on_select.clone();
    let writer = writer.clone();
    let reload_cb = reload_cb.clone();
    let tab_history = tab_history.clone();
    let tab_pinned = tab_pinned.clone();

    key_ctrl.connect_key_pressed(move |_, key, _, mods| {
        let ctrl = mods.contains(ModifierType::CONTROL_MASK);
        let shift = mods.contains(ModifierType::SHIFT_MASK);

        match key {
            Key::Escape => {
                if let Some(w) = window_weak.upgrade() {
                    w.hide();
                }
                glib::Propagation::Stop
            }
            Key::Up => {
                let cur = selection.selected();
                if cur != gtk4::INVALID_LIST_POSITION && cur > 0 {
                    let next = cur - 1;
                    selection.set_selected(next);
                    scroll_selection_into_view(&scroller, next, selection.n_items());
                }
                glib::Propagation::Stop
            }
            Key::Down => {
                let n = selection.n_items();
                let cur = selection.selected();
                if n > 0 && cur != gtk4::INVALID_LIST_POSITION && cur + 1 < n {
                    let next = cur + 1;
                    selection.set_selected(next);
                    if next + 10 >= n {
                        model.borrow_mut().load_more(&reader);
                    }
                    scroll_selection_into_view(&scroller, next, selection.n_items());
                }
                glib::Propagation::Stop
            }
            Key::Return | Key::KP_Enter => {
                if let Some(obj) = selection.selected_item().and_downcast::<ClipObject>() {
                    on_select(obj.summary(), current_target.borrow().clone(), !shift);
                }
                glib::Propagation::Stop
            }
            Key::p | Key::P if ctrl => {
                if let Some(obj) = selection.selected_item().and_downcast::<ClipObject>() {
                    let summary = obj.summary();
                    let writer = writer.clone();
                    let reload_cb = reload_cb.clone();
                    glib::MainContext::default().spawn_local(async move {
                        writer.set_pinned(summary.id, !summary.pinned).await;
                        reload_cb();
                    });
                }
                glib::Propagation::Stop
            }
            Key::Delete => {
                if !should_delete_item(search_entry.text().is_empty(), shift) {
                    return glib::Propagation::Proceed;
                }
                if let Some(obj) = selection.selected_item().and_downcast::<ClipObject>() {
                    let summary = obj.summary();
                    let writer = writer.clone();
                    let reload_cb = reload_cb.clone();
                    glib::MainContext::default().spawn_local(async move {
                        writer.delete(summary.id).await;
                        reload_cb();
                    });
                }
                glib::Propagation::Stop
            }
            Key::Tab if ctrl => {
                if tab_history.is_active() {
                    tab_pinned.set_active(true);
                } else {
                    tab_history.set_active(true);
                }
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    });

    window.add_controller(key_ctrl);
}

fn scroll_selection_into_view(scroller: &ScrolledWindow, index: u32, total: u32) {
    if total == 0 {
        return;
    }
    let adj = scroller.vadjustment();
    let upper = adj.upper();
    let page = adj.page_size();
    if upper <= page {
        return;
    }
    let row_h = upper / f64::from(total);
    let top = f64::from(index) * row_h;
    let bottom = top + row_h;
    let cur = adj.value();
    if top < cur {
        adj.set_value(top);
    } else if bottom > cur + page {
        adj.set_value((bottom - page).max(0.0));
    }
}
