// SPDX-License-Identifier: GPL-3.0-or-later

//! ListView row factory binding `ClipObject` into GTK4 widgets.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use clipd_core::ItemKind;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Image, Label, Orientation, Picture};

use crate::ingest::unix_now;

use super::clip_object::ClipObject;
use super::format_relative_time;
use super::thumb_cache::ThumbCache;

/// Construct a reusable row widget tree for `SignalListItemFactory::setup`.
pub fn build_row_widget() -> GtkBox {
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

    let pin_icon = Image::from_icon_name("view-pin-symbolic");
    pin_icon.set_valign(Align::Center);
    pin_icon.add_css_class("c-pin-badge");
    pin_icon.set_visible(false);

    root.append(&thumb);
    root.append(&text_col);
    root.append(&pin_icon);
    root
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
    let Some(pin_icon) = text_col.next_sibling().and_downcast::<Image>() else {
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
    pin_icon.set_visible(summary.pinned);

    if summary.kind == ItemKind::Image {
        if let Some(rel_thumb) = &summary.thumb_path {
            let tex = thumb_cache.borrow_mut().get_or_load(data_dir, rel_thumb);
            thumb.set_paintable(tex.as_ref());
            thumb.set_visible(tex.is_some());
        } else {
            thumb.set_paintable(None::<&gtk4::gdk::Texture>);
            thumb.set_visible(false);
        }
    } else {
        thumb.set_paintable(None::<&gtk4::gdk::Texture>);
        thumb.set_visible(false);
    }
}
