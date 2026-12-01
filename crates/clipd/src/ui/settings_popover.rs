// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings popover for TTL, paste key, and two-step "Clear all" confirmation.

use std::cell::RefCell;
use std::rc::Rc;

use clipd_core::{AppPaths, Config, PasteKey, TtlSetting};
use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Button, DropDown, Label, Orientation, Popover, StringList};

use crate::ingest::WriterHandle;

/// Build the settings popover attached to a menu button.
pub fn build_settings_popover(
    config: Rc<RefCell<Config>>,
    paths: AppPaths,
    writer: WriterHandle,
    on_cleared: Rc<dyn Fn()>,
) -> Popover {
    let popover = Popover::new();
    let root = GtkBox::new(Orientation::Vertical, 10);
    root.set_margin_top(10);
    root.set_margin_bottom(10);
    root.set_margin_start(10);
    root.set_margin_end(10);

    // TTL selector
    let ttl_lbl = Label::new(Some("Tự động xoá sau (TTL)"));
    ttl_lbl.set_xalign(0.0);
    let ttl_list = StringList::new(&["Tắt", "1 giờ", "12 giờ", "24 giờ", "7 ngày"]);
    let ttl_dd = DropDown::new(Some(ttl_list), gtk4::Expression::NONE);
    ttl_dd.set_selected(ttl_to_index(config.borrow().ttl));
    {
        let config = config.clone();
        let paths = paths.clone();
        ttl_dd.connect_selected_notify(move |dd| {
            let ttl = index_to_ttl(dd.selected());
            let mut cfg = config.borrow_mut();
            cfg.ttl = ttl;
            let _ = cfg.save(&paths);
        });
    }

    // Paste key selector
    let key_lbl = Label::new(Some("Phím dán mặc định"));
    key_lbl.set_xalign(0.0);
    let key_list = StringList::new(&["Ctrl+V", "Ctrl+Shift+V", "Shift+Insert"]);
    let key_dd = DropDown::new(Some(key_list), gtk4::Expression::NONE);
    key_dd.set_selected(paste_key_to_index(config.borrow().paste_key));
    {
        let config = config.clone();
        let paths = paths.clone();
        key_dd.connect_selected_notify(move |dd| {
            let pk = index_to_paste_key(dd.selected());
            let mut cfg = config.borrow_mut();
            cfg.paste_key = pk;
            let _ = cfg.save(&paths);
        });
    }

    // Two-step Clear All button
    let clear_btn = Button::with_label("Xoá tất cả (giữ đã pin)");
    clear_btn.add_css_class("destructive-action");
    let armed = Rc::new(RefCell::new(false));
    {
        let armed = armed.clone();
        let popover_weak = popover.downgrade();
        clear_btn.connect_clicked(move |btn| {
            let mut is_armed = armed.borrow_mut();
            if !*is_armed {
                *is_armed = true;
                btn.set_label("Nhấn lần nữa để xác nhận xoá");
                return;
            }
            *is_armed = false;
            btn.set_label("Xoá tất cả (giữ đã pin)");
            let writer = writer.clone();
            let on_cleared = on_cleared.clone();
            let popover_weak = popover_weak.clone();
            gtk4::glib::MainContext::default().spawn_local(async move {
                writer.clear_all().await;
                on_cleared();
                if let Some(p) = popover_weak.upgrade() {
                    p.popdown();
                }
            });
        });
    }

    root.append(&ttl_lbl);
    root.append(&ttl_dd);
    root.append(&key_lbl);
    root.append(&key_dd);
    root.append(&clear_btn);
    popover.set_child(Some(&root));
    popover
}

fn ttl_to_index(ttl: TtlSetting) -> u32 {
    match ttl {
        TtlSetting::Off => 0,
        TtlSetting::OneHour => 1,
        TtlSetting::TwelveHours => 2,
        TtlSetting::TwentyFourHours => 3,
        TtlSetting::SevenDays => 4,
    }
}

fn index_to_ttl(idx: u32) -> TtlSetting {
    match idx {
        0 => TtlSetting::Off,
        1 => TtlSetting::OneHour,
        2 => TtlSetting::TwelveHours,
        4 => TtlSetting::SevenDays,
        _ => TtlSetting::TwentyFourHours,
    }
}

fn paste_key_to_index(pk: PasteKey) -> u32 {
    match pk {
        PasteKey::CtrlV => 0,
        PasteKey::CtrlShiftV => 1,
        PasteKey::ShiftInsert => 2,
    }
}

fn index_to_paste_key(idx: u32) -> PasteKey {
    match idx {
        1 => PasteKey::CtrlShiftV,
        2 => PasteKey::ShiftInsert,
        _ => PasteKey::CtrlV,
    }
}
