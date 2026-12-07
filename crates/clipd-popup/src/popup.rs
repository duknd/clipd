// SPDX-License-Identifier: GPL-3.0-or-later

//! Single-use GTK4 popup window for clipboard history and pinned items.
//! Exits immediately when dismissed or after an item is selected.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use clipd_core::{AppPaths, Config, StoreReader};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Application, ApplicationWindow, Box as GtkBox, ListItem, ListView, Orientation, PolicyType,
    ScrolledWindow, SearchEntry, SignalListItemFactory, SingleSelection, Stack, ToggleButton,
};

use super::clip_object::ClipObject;
use super::daemon_client;
use super::layer::try_configure_layer_shell;
use super::list_model::{ClipListModel, ListTab};
use super::popup_keys::{attach_key_controller, OnSelectCallback};
use super::row::{bind_row_widget, build_row_widget, RowAction, RowActionCallback};
use super::settings_panel::build_settings_panel;
use super::thumb_cache::{ThumbCache, THUMB_CACHE_CAPACITY};

const PAGE_LIST: &str = "list";
const PAGE_SETTINGS: &str = "settings";

/// Build and present the clipboard popup window, closing the application on dismissal.
pub fn present_popup(
    app: &Application,
    paths: AppPaths,
    reader: Rc<StoreReader>,
    config: Rc<RefCell<Config>>,
    toggle_ts_ms: Option<i64>,
    monotonic_ms_fn: fn() -> i64,
) {
    let t0 = Instant::now();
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

    let on_row_action: RowActionCallback = {
        let model = model.clone();
        let window_weak = window.downgrade();
        Rc::new(move |summary, action| match action {
            // Same as Shift+Enter: copy only, then close the popup.
            RowAction::Copy => {
                daemon_client::select(summary.id, false);
                if let Some(w) = window_weak.upgrade() {
                    w.close();
                }
            }
            RowAction::TogglePin => {
                daemon_client::pin(summary.id, !summary.pinned);
                model.borrow_mut().set_pinned(summary.id, !summary.pinned);
            }
            RowAction::Delete => {
                daemon_client::delete(summary.id);
                model.borrow_mut().remove(summary.id);
            }
        })
    };

    let settings_btn = ToggleButton::new();
    settings_btn.set_icon_name("emblem-system-symbolic");
    settings_btn.set_tooltip_text(Some("Cài đặt"));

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
    let thumb_cache = ThumbCache::spawn(THUMB_CACHE_CAPACITY);
    let factory = SignalListItemFactory::new();
    {
        let on_row_action = on_row_action.clone();
        factory.connect_setup(move |_, list_item| {
            let Some(item) = list_item.downcast_ref::<ListItem>() else {
                return;
            };
            item.set_child(Some(&build_row_widget(item, &on_row_action)));
        });
    }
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

    // The settings page takes the place of the tabs and the list while the gear is on.
    let list_page = GtkBox::new(Orientation::Vertical, 0);
    list_page.append(&tabs);
    list_page.append(&scroller);
    let on_cleared: Rc<dyn Fn()> = {
        let reload_cb = reload_cb.clone();
        let settings_btn = settings_btn.downgrade();
        Rc::new(move || {
            reload_cb();
            if let Some(btn) = settings_btn.upgrade() {
                btn.set_active(false);
            }
        })
    };
    let pages = Stack::new();
    pages.add_named(&list_page, Some(PAGE_LIST));
    pages.add_named(
        &build_settings_panel(config, on_cleared),
        Some(PAGE_SETTINGS),
    );
    {
        let pages = pages.clone();
        let search_entry = search_entry.clone();
        settings_btn.connect_toggled(move |btn| {
            if btn.is_active() {
                pages.set_visible_child_name(PAGE_SETTINGS);
            } else {
                pages.set_visible_child_name(PAGE_LIST);
                search_entry.grab_focus();
            }
        });
    }

    root.append(&header);
    root.append(&pages);
    window.set_child(Some(&root));

    let t_widgets = t0.elapsed();

    // Load initial page
    model.borrow_mut().set_tab(ListTab::History, &reader);
    if selection.n_items() > 0 {
        selection.set_selected(0);
    }
    let t_reload = t0.elapsed();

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

    let on_select: OnSelectCallback = {
        let window_weak = window.downgrade();
        Rc::new(move |summary, paste_requested| {
            daemon_client::select(summary.id, paste_requested);
            if let Some(w) = window_weak.upgrade() {
                w.close();
            }
        })
    };

    // Click / activate row -> select & paste
    {
        let selection = selection.clone();
        let on_select = on_select.clone();
        list_view.connect_activate(move |_, pos| {
            if let Some(obj) = selection.item(pos).and_downcast::<ClipObject>() {
                on_select(obj.summary(), true);
            }
        });
    }

    attach_key_controller(
        &window,
        &search_entry,
        &scroller,
        &model,
        &reader,
        &selection,
        &on_select,
        &on_row_action,
        &tab_history,
        &tab_pinned,
        &settings_btn,
    );

    // Exit immediately when popup loses focus after having been active
    let was_active = Rc::new(Cell::new(false));
    window.connect_is_active_notify(move |win| {
        if win.is_active() {
            was_active.set(true);
        } else if was_active.get() {
            win.close();
        }
    });

    if let Some(token) = std::env::var("XDG_ACTIVATION_TOKEN")
        .ok()
        .or_else(|| std::env::var("DESKTOP_STARTUP_ID").ok())
        .filter(|s| !s.trim().is_empty())
    {
        window.set_startup_id(&token);
    }

    // Log first frame latency after toggle
    let logged_first_frame = Rc::new(Cell::new(false));
    window.add_tick_callback(move |_, _| {
        if !logged_first_frame.get() {
            logged_first_frame.set(true);
            let elapsed_ms = toggle_ts_ms
                .map(|ts| monotonic_ms_fn().saturating_sub(ts))
                .unwrap_or_else(|| t0.elapsed().as_millis() as i64);
            log::info!("first frame after toggle: {elapsed_ms} ms");
        }
        glib::ControlFlow::Break
    });

    window.present();
    search_entry.grab_focus();
    log::debug!(
        "popup present timing: widgets={t_widgets:?}, reload={:?}, present={:?}",
        t_reload.saturating_sub(t_widgets),
        t0.elapsed().saturating_sub(t_reload),
    );
}
