// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings page for TTL, paste key, and two-step "Clear all" confirmation.
//!
//! The page lives inside the popup window instead of a popover, and offers its choices
//! as buttons instead of drop-downs: on GNOME, closing a popup surface hands the keyboard
//! focus to another window, and the popup closes when it loses focus.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use clipd_core::{Config, PasteKey, TtlSetting};
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation, ToggleButton};

use super::daemon_client;

const TTL_CHOICES: [(&str, TtlSetting); 5] = [
    ("Tắt", TtlSetting::Off),
    ("1 giờ", TtlSetting::OneHour),
    ("12 giờ", TtlSetting::TwelveHours),
    ("24 giờ", TtlSetting::TwentyFourHours),
    ("7 ngày", TtlSetting::SevenDays),
];

const PASTE_KEY_CHOICES: [(&str, PasteKey); 3] = [
    ("Ctrl+V", PasteKey::CtrlV),
    ("Ctrl+Shift+V", PasteKey::CtrlShiftV),
    ("Shift+Insert", PasteKey::ShiftInsert),
];

const CLEAR_LABEL: &str = "Xoá tất cả (giữ đã pin)";
const CLEAR_CONFIRM_LABEL: &str = "Nhấn lần nữa để xác nhận xoá";

/// Build the settings page shown in place of the clip list.
pub fn build_settings_panel(config: Rc<RefCell<Config>>, on_cleared: Rc<dyn Fn()>) -> GtkBox {
    let current_ttl = config.borrow().ttl;
    let ttl_row = choice_row(&TTL_CHOICES, current_ttl, {
        let config = config.clone();
        move |ttl| {
            config.borrow_mut().ttl = ttl;
            daemon_client::set_ttl(ttl);
        }
    });
    let current_key = config.borrow().paste_key;
    let key_row = choice_row(&PASTE_KEY_CHOICES, current_key, move |key| {
        config.borrow_mut().paste_key = key;
        daemon_client::set_paste_key(key);
    });

    let root = GtkBox::new(Orientation::Vertical, 8);
    root.add_css_class("c-settings");
    root.set_valign(Align::Start);
    root.append(&section_label("Tự động xoá sau (TTL)"));
    root.append(&ttl_row);
    root.append(&section_label("Phím dán mặc định"));
    root.append(&key_row);
    root.append(&clear_button(on_cleared));
    root
}

fn section_label(text: &str) -> Label {
    let label = Label::new(Some(text));
    label.set_xalign(0.0);
    label
}

/// A row of linked toggle buttons that behaves like a radio group.
fn choice_row<T: Copy + PartialEq + 'static>(
    choices: &[(&str, T)],
    current: T,
    on_pick: impl Fn(T) + 'static,
) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 0);
    row.add_css_class("linked");
    let on_pick = Rc::new(on_pick);
    let mut group: Option<ToggleButton> = None;
    for &(label, value) in choices {
        let btn = ToggleButton::with_label(label);
        btn.set_hexpand(true);
        btn.set_group(group.as_ref());
        btn.set_active(value == current);
        let on_pick = on_pick.clone();
        btn.connect_toggled(move |b| {
            if b.is_active() {
                on_pick(value);
            }
        });
        row.append(&btn);
        group.get_or_insert(btn);
    }
    row
}

/// "Clear all" needs a second click before it removes the unpinned history.
fn clear_button(on_cleared: Rc<dyn Fn()>) -> Button {
    let btn = Button::with_label(CLEAR_LABEL);
    btn.add_css_class("destructive-action");
    let armed = Cell::new(false);
    btn.connect_clicked(move |btn| {
        if !armed.replace(true) {
            btn.set_label(CLEAR_CONFIRM_LABEL);
            return;
        }
        armed.set(false);
        btn.set_label(CLEAR_LABEL);
        daemon_client::clear();
        on_cleared();
    });
    btn
}
