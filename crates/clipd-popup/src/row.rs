// SPDX-License-Identifier: GPL-3.0-or-later

//! ListView row factory binding `ClipObject` into GTK4 widgets.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use clipd_core::{unix_now, ItemKind, ItemSummary};
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, ListItem, Orientation, Picture};

use super::clip_object::ClipObject;
use super::thumb_cache::ThumbCache;
use super::ui_helpers::format_relative_time;

/// What a row button asks for; the keyboard shortcuts run the same actions.
#[derive(Debug, Clone, Copy)]
pub enum RowAction {
    TogglePin,
    Delete,
}

pub type RowActionCallback = Rc<dyn Fn(ItemSummary, RowAction)>;

/// Construct a reusable row widget tree for `SignalListItemFactory::setup`. Its buttons
/// act on whichever clip `item` holds when they are clicked.
pub fn build_row_widget(item: &ListItem, on_action: &RowActionCallback) -> GtkBox {
    let root = GtkBox::new(Orientation::Horizontal, 10);
    root.add_css_class("c-row");

    let thumb = Picture::new();
    thumb.set_size_request(48, 48);
    thumb.set_can_shrink(true);
    thumb.add_css_class("c-thumb");
    thumb.set_visible(false);

    let text_col = GtkBox::new(Orientation::Vertical, 2);
    text_col.set_hexpand(true);

    let preview = Label::new(None);
    preview.set_xalign(0.0);
    preview.set_lines(2);
    preview.set_max_width_chars(44);
    preview.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    preview.set_wrap(true);
    preview.add_css_class("c-row-preview");

    let meta = Label::new(None);
    meta.set_xalign(0.0);
    meta.add_css_class("c-row-meta");

    text_col.append(&preview);
    text_col.append(&meta);

    let actions = GtkBox::new(Orientation::Horizontal, 2);
    actions.set_valign(Align::Center);
    actions.append(&action_button(
        "view-pin-symbolic",
        item,
        on_action,
        RowAction::TogglePin,
    ));
    let delete_btn = action_button("user-trash-symbolic", item, on_action, RowAction::Delete);
    delete_btn.set_tooltip_text(Some("Xoá"));
    actions.append(&delete_btn);

    root.append(&thumb);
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
    let Some(thumb) = root.first_child().and_downcast::<Picture>() else {
        return;
    };
    let Some(text_col) = thumb.next_sibling().and_downcast::<GtkBox>() else {
        return;
    };
    let Some(pin_btn) = text_col
        .next_sibling()
        .and_then(|actions| actions.first_child())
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

    if summary.kind == ItemKind::Image {
        if let Some(rel_thumb) = &summary.thumb_path {
            thumb_cache
                .borrow_mut()
                .bind_or_load(data_dir, rel_thumb, &thumb);
            return;
        }
    }
    thumb_cache.borrow_mut().clear_binding(&thumb);
}
