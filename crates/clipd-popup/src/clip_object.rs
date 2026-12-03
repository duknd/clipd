// SPDX-License-Identifier: GPL-3.0-or-later

//! GObject wrapper around `clipd_core::ItemSummary` for `gio::ListStore`.

use std::cell::RefCell;

use clipd_core::ItemSummary;
use gtk4::glib;
use gtk4::subclass::prelude::*;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct ClipObject {
        pub summary: RefCell<Option<ItemSummary>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ClipObject {
        const NAME: &'static str = "ClipdClipObject";
        type Type = super::ClipObject;
    }

    impl ObjectImpl for ClipObject {}
}

glib::wrapper! {
    pub struct ClipObject(ObjectSubclass<imp::ClipObject>);
}

impl ClipObject {
    pub fn new(summary: ItemSummary) -> Self {
        let obj: Self = glib::Object::new();
        *obj.imp().summary.borrow_mut() = Some(summary);
        obj
    }

    pub fn id(&self) -> i64 {
        self.imp()
            .summary
            .borrow()
            .as_ref()
            .expect("ClipObject initialized with ItemSummary")
            .id
    }

    pub fn summary(&self) -> ItemSummary {
        self.imp()
            .summary
            .borrow()
            .clone()
            .expect("ClipObject initialized with ItemSummary")
    }
}
