// SPDX-License-Identifier: GPL-3.0-or-later

//! ListView row factory binding `ClipObject` into GTK4 widgets.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use clipd_core::{unix_now, ItemKind, ItemSummary};
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Label, ListItem, Orientation, Overflow, Overlay, Picture,
};

use super::clip_object::ClipObject;
use super::thumb_cache::ThumbCache;
use super::ui_helpers::format_relative_time;

/// Fixed thumbnail slot: wide or tall images are scaled down to fit inside it, so a
/// panorama cannot push the text column aside and every image row lines up.
const THUMB_SLOT_WIDTH: i32 = 96;
const THUMB_SLOT_HEIGHT: i32 = 48;

/// What a row button asks for; the keyboard shortcuts run the same actions.
#[derive(Debug, Clone, Copy)]
pub enum RowAction {
    /// Copy only, without pasting into the previous window.
    Copy,
    TogglePin,
    Delete,
}

pub type RowActionCallback = Rc<dyn Fn(ItemSummary, RowAction)>;

/// Construct a reusable row widget tree for `SignalListItemFactory::setup`. Its buttons
/// act on whichever clip `item` holds when they are clicked.
pub fn build_row_widget(item: &ListItem, on_action: &RowActionCallback) -> GtkBox {
    let root = GtkBox::new(Orientation::Horizontal, 10);
    root.add_css_class("c-row");

    // The picture is an overlay child: an overlay is measured by its main child only (none
    // here, so just the size request), and the picture is stretched to the slot and draws
    // the image aspect-fitted inside it. A plain box would grow to the picture's width.
    let thumb = Picture::new();
    thumb.set_can_shrink(true);
    let thumb_slot = Overlay::new();
    thumb_slot.set_size_request(THUMB_SLOT_WIDTH, THUMB_SLOT_HEIGHT);
    thumb_slot.set_valign(Align::Center);
    thumb_slot.set_overflow(Overflow::Hidden);
    thumb_slot.add_css_class("c-thumb");
    thumb_slot.add_overlay(&thumb);
    thumb_slot.set_visible(false);

    let text_col = GtkBox::new(Orientation::Vertical, 2);
    text_col.set_hexpand(true);

    let preview = Label::new(None);
    preview.set_xalign(0.0);
    preview.set_lines(2);
    preview.set_max_width_chars(44);
    preview.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    preview.set_wrap(true);
    // A URL or token has no spaces; word-only wrapping would make the whole string the
    // row's minimum width and stretch the popup across the screen.
    preview.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    preview.add_css_class("c-row-preview");

    let meta = Label::new(None);
    meta.set_xalign(0.0);
    meta.add_css_class("c-row-meta");

    text_col.append(&preview);
    text_col.append(&meta);

    let actions = GtkBox::new(Orientation::Horizontal, 2);
    actions.set_valign(Align::Center);
    let copy_btn = action_button("edit-copy-symbolic", item, on_action, RowAction::Copy);
    copy_btn.set_tooltip_text(Some("Copy (không dán)"));
    actions.append(&copy_btn);
    actions.append(&action_button(
        "view-pin-symbolic",
        item,
        on_action,
        RowAction::TogglePin,
    ));
    let delete_btn = action_button("user-trash-symbolic", item, on_action, RowAction::Delete);
    delete_btn.set_tooltip_text(Some("Xoá"));
    actions.append(&delete_btn);

    root.append(&thumb_slot);
    root.append(&text_col);
    root.append(&actions);
    root
}

fn action_button(
    icon: &str,
    item: &ListItem,
    on_action: &RowActionCallback,
    action: RowAction,
) -> Button {
    let btn = Button::from_icon_name(icon);
    btn.add_css_class("flat");
    btn.add_css_class("c-row-action");
    // Clicks must not take the keyboard focus away from the search entry.
    btn.set_can_focus(false);
    let item = item.downgrade();
    let on_action = on_action.clone();
    btn.connect_clicked(move |_| {
        let clip = item
            .upgrade()
            .and_then(|i| i.item())
            .and_downcast::<ClipObject>();
        if let Some(clip) = clip {
            on_action(clip.summary(), action);
        }
    });
    btn
}

/// Bind a `ClipObject` onto the widget tree created by `build_row_widget`.
pub fn bind_row_widget(
    root: &GtkBox,
    obj: &ClipObject,
    data_dir: &Path,
    thumb_cache: &Rc<RefCell<ThumbCache>>,
) {
    let summary = obj.summary();
    let Some(thumb_slot) = root.first_child().and_downcast::<Overlay>() else {
        return;
    };
    let Some(thumb) = thumb_slot.first_child().and_downcast::<Picture>() else {
        return;
    };
    let Some(text_col) = thumb_slot.next_sibling().and_downcast::<GtkBox>() else {
        return;
    };
    let Some(pin_btn) = text_col
        .next_sibling()
        .and_then(|actions| actions.first_child())
        .and_then(|copy_btn| copy_btn.next_sibling())
        .and_downcast::<Button>()
    else {
        return;
    };
    let Some(preview_lbl) = text_col.first_child().and_downcast::<Label>() else {
        return;
    };
    let Some(meta_lbl) = preview_lbl.next_sibling().and_downcast::<Label>() else {
        return;
    };

    preview_lbl.set_text(&summary.preview);
    let rel_time = format_relative_time(summary.last_used_at, unix_now());
    meta_lbl.set_text(&rel_time);
    pin_btn.set_tooltip_text(Some(if summary.pinned { "Bỏ pin" } else { "Pin" }));
    if summary.pinned {
        pin_btn.add_css_class("is-pinned");
    } else {
        pin_btn.remove_css_class("is-pinned");
    }

    // The slot stays up while the thumbnail loads, so the row does not jump.
    let rel_thumb = summary
        .thumb_path
        .as_deref()
        .filter(|_| summary.kind == ItemKind::Image);
    thumb_slot.set_visible(rel_thumb.is_some());
    match rel_thumb {
        Some(rel) => thumb_cache.borrow_mut().bind_or_load(data_dir, rel, &thumb),
        None => thumb_cache.borrow_mut().clear_binding(&thumb),
    }
}
