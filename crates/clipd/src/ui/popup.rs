// SPDX-License-Identifier: GPL-3.0-or-later

//! Pre-built, fast-toggle GTK4 popup window for clipboard history and pinned items.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use clipd_core::{AppPaths, Config, ItemSummary, StoreReader};
use gtk4::gdk::{self, Key, ModifierType};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Application, ApplicationWindow, Box as GtkBox, EventControllerKey, Label, ListItem, ListView,
    MenuButton, Orientation, PolicyType, PropagationPhase, ScrolledWindow, SearchEntry,
    SignalListItemFactory, SingleSelection, ToggleButton,
};

use crate::backend::Target;
use crate::ingest::WriterHandle;

use super::clip_object::ClipObject;
use super::layer::try_configure_layer_shell;
use super::list_model::{ClipListModel, ListTab};
use super::row::{bind_row_widget, build_row_widget};
use super::settings_popover::build_settings_popover;
use super::thumb_cache::{ThumbCache, THUMB_CACHE_CAPACITY};

pub type OnSelectCallback = Rc<dyn Fn(ItemSummary, Option<Target>, bool)>;

/// Pre-built clipboard popup window kept hidden between toggles for sub-50ms presentation.
#[derive(Clone)]
pub struct PopupWindow {
    window: ApplicationWindow,
    search_entry: SearchEntry,
    selection: SingleSelection,
    model: Rc<RefCell<ClipListModel>>,
    reader: Rc<StoreReader>,
    writer: WriterHandle,
    current_target: Rc<RefCell<Option<Target>>>,
    tab_history: ToggleButton,
    tab_pinned: ToggleButton,
}

impl PopupWindow {
    pub fn new(
        app: &Application,
        paths: AppPaths,
        reader: Rc<StoreReader>,
        writer: WriterHandle,
        config: Rc<RefCell<Config>>,
        on_select: OnSelectCallback,
    ) -> Self {
        let window = ApplicationWindow::builder()
            .application(app)
            .title("clipd")
            .default_width(420)
            .default_height(520)
            .resizable(false)
            .decorated(false)
            .build();
        window.add_css_class("c-popup");
        let _is_layer = try_configure_layer_shell(&window);

        let root = GtkBox::new(Orientation::Vertical, 0);
        root.add_css_class("c-root");

        // Header: search entry + settings button
        let header = GtkBox::new(Orientation::Horizontal, 6);
        header.add_css_class("c-header");

        let search_entry = SearchEntry::new();
        search_entry.set_hexpand(true);
        search_entry.set_placeholder_text(Some("Tìm kiếm lịch sử..."));
        search_entry.add_css_class("c-search");

        let model = Rc::new(RefCell::new(ClipListModel::new()));
        let selection = SingleSelection::new(Some(model.borrow().store().clone()));
        selection.set_autoselect(true);

        let reload_cb: Rc<dyn Fn()> = {
            let model = model.clone();
            let reader = reader.clone();
            let selection = selection.clone();
            Rc::new(move || {
                model.borrow_mut().reload(&reader);
                if selection.n_items() > 0 {
                    selection.set_selected(0);
                }
            })
        };

        let settings_btn = MenuButton::new();
        settings_btn.set_icon_name("emblem-system-symbolic");
        settings_btn.set_tooltip_text(Some("Cài đặt"));
        let popover =
            build_settings_popover(config, paths.clone(), writer.clone(), reload_cb.clone());
        settings_btn.set_popover(Some(&popover));

        header.append(&search_entry);
        header.append(&settings_btn);

        // Tabs
        let tabs = GtkBox::new(Orientation::Horizontal, 6);
        tabs.add_css_class("c-tabs");
        let tab_history = ToggleButton::with_label("Lịch sử");
        let tab_pinned = ToggleButton::with_label("Đã pin");
        tab_history.set_active(true);
        tab_pinned.set_group(Some(&tab_history));
        tab_history.add_css_class("c-tab-btn");
        tab_pinned.add_css_class("c-tab-btn");
        tabs.append(&tab_history);
        tabs.append(&tab_pinned);

        // ListView
        let thumb_cache = Rc::new(RefCell::new(ThumbCache::new(THUMB_CACHE_CAPACITY)));
        let factory = SignalListItemFactory::new();
        factory.connect_setup(|_, list_item| {
            let Some(item) = list_item.downcast_ref::<ListItem>() else {
                return;
            };
            item.set_child(Some(&build_row_widget()));
        });
        {
            let data_dir = paths.data_dir.clone();
            let thumb_cache = thumb_cache.clone();
            factory.connect_bind(move |_, list_item| {
                let Some(item) = list_item.downcast_ref::<ListItem>() else {
                    return;
                };
                let Some(obj) = item.item().and_downcast::<ClipObject>() else {
                    return;
                };
                let Some(row_box) = item.child().and_downcast::<GtkBox>() else {
                    return;
                };
                bind_row_widget(&row_box, &obj, &data_dir, &thumb_cache);
            });
        }

        let list_view = ListView::new(Some(selection.clone()), Some(factory));
        list_view.add_css_class("c-list");
        list_view.set_single_click_activate(true);

        let empty_lbl = Label::new(Some("Chưa có mục nào"));
        empty_lbl.add_css_class("c-empty");

        let scroller = ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(PolicyType::Never)
            .child(&list_view)
            .build();

        // Infinite scroll pagination
        {
            let model = model.clone();
            let reader = reader.clone();
            let vadj = scroller.vadjustment();
            vadj.connect_value_changed(move |adj| {
                if adj.value() + adj.page_size() + 120.0 >= adj.upper() {
                    model.borrow_mut().load_more(&reader);
                }
            });
        }

        root.append(&header);
        root.append(&tabs);
        root.append(&scroller);
        window.set_child(Some(&root));

        let current_target: Rc<RefCell<Option<Target>>> = Rc::new(RefCell::new(None));

        // Tab switching
        {
            let model = model.clone();
            let reader = reader.clone();
            let selection = selection.clone();
            tab_history.connect_toggled(move |btn| {
                if btn.is_active() {
                    model.borrow_mut().set_tab(ListTab::History, &reader);
                    if selection.n_items() > 0 {
                        selection.set_selected(0);
                    }
                }
            });
        }
        {
            let model = model.clone();
            let reader = reader.clone();
            let selection = selection.clone();
            tab_pinned.connect_toggled(move |btn| {
                if btn.is_active() {
                    model.borrow_mut().set_tab(ListTab::Pinned, &reader);
                    if selection.n_items() > 0 {
                        selection.set_selected(0);
                    }
                }
            });
        }

        // Search debounce 50ms
        let debounce_id: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
        {
            let model = model.clone();
            let reader = reader.clone();
            let selection = selection.clone();
            let debounce_id = debounce_id.clone();
            search_entry.connect_search_changed(move |entry| {
                if let Some(id) = debounce_id.borrow_mut().take() {
                    id.remove();
                }
                let q = entry.text().to_string();
                let model = model.clone();
                let reader = reader.clone();
                let selection = selection.clone();
                let debounce_id_inner = debounce_id.clone();
                let source = glib::timeout_add_local_once(Duration::from_millis(50), move || {
                    *debounce_id_inner.borrow_mut() = None;
                    model.borrow_mut().set_query(q, &reader);
                    if selection.n_items() > 0 {
                        selection.set_selected(0);
                    }
                });
                *debounce_id.borrow_mut() = Some(source);
            });
        }

        // Click / activate row -> select & paste
        {
            let selection = selection.clone();
            let current_target = current_target.clone();
            let on_select = on_select.clone();
            list_view.connect_activate(move |_, pos| {
                if let Some(obj) = selection.item(pos).and_downcast::<ClipObject>() {
                    on_select(obj.summary(), current_target.borrow().clone(), true);
                }
            });
        }

        // Keyboard navigation & actions
        let key_ctrl = EventControllerKey::new();
        key_ctrl.set_propagation_phase(PropagationPhase::Capture);
        {
            let window_weak = window.downgrade();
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
                            selection.set_selected(cur - 1);
                        }
                        glib::Propagation::Stop
                    }
                    Key::Down => {
                        let n = selection.n_items();
                        let cur = selection.selected();
                        if n > 0 && cur != gtk4::INVALID_LIST_POSITION && cur + 1 < n {
                            selection.set_selected(cur + 1);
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
        }
        window.add_controller(key_ctrl);

        // Auto-hide when popup loses focus
        window.connect_is_active_notify(|win| {
            if !win.is_active() && win.is_visible() {
                win.hide();
            }
        });

        // Hide instead of destroying on close request
        window.connect_close_request(|win| {
            win.hide();
            glib::Propagation::Stop
        });

        Self {
            window,
            search_entry,
            selection,
            model,
            reader,
            writer,
            current_target,
            tab_history,
            tab_pinned,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn hide(&self) {
        self.window.hide();
    }

    /// Reload first page and present the window with an optional activation token.
    pub fn present_with_target(&self, target: Option<Target>, startup_id: Option<&str>) {
        let start = Instant::now();
        *self.current_target.borrow_mut() = target;
        self.tab_history.set_active(true);
        self.search_entry.set_text("");
        self.model
            .borrow_mut()
            .set_tab(ListTab::History, &self.reader);
        if self.selection.n_items() > 0 {
            self.selection.set_selected(0);
        }
        if let Some(token) = startup_id {
            self.window.set_startup_id(token);
        }
        self.window.present();
        self.search_entry.grab_focus();
        log::debug!("popup presented in {:?}", start.elapsed());
    }

    /// Refresh visible list if the popup is currently open.
    pub fn refresh_if_visible(&self) {
        if self.window.is_visible() {
            self.model.borrow_mut().reload(&self.reader);
        }
    }

    pub fn writer(&self) -> &WriterHandle {
        &self.writer
    }
}
