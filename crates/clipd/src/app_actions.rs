// SPDX-License-Identifier: GPL-3.0-or-later

//! GAction registration on `io.github.duknd.Clipd` daemon application.

use std::cell::RefCell;
use std::rc::Rc;

use clipd_core::{AppPaths, Config, PasteKey, StoreReader, TtlSetting};
use gio::prelude::*;
use gio::Application;
use glib::VariantTy;

use crate::backend::Backend;
use crate::ingest::WriterHandle;
use crate::popup_spawn::PopupManager;

#[allow(clippy::too_many_arguments)]
pub fn register_actions(
    app: &Application,
    backend: &Backend,
    reader: &Rc<StoreReader>,
    writer: &WriterHandle,
    config: &Rc<RefCell<Config>>,
    paths: &AppPaths,
    popup: &PopupManager,
) {
    // Action: toggle(token: s)
    let toggle_action = gio::SimpleAction::new("toggle", Some(VariantTy::STRING));
    {
        let backend = backend.clone();
        let popup = popup.clone();
        toggle_action.connect_activate(move |_, param| {
            let token = param
                .and_then(|v| v.get::<String>())
                .filter(|s| !s.trim().is_empty());
            popup.toggle(&backend, token);
        });
    }
    app.add_action(&toggle_action);

    // Action: quit
    let quit_action = gio::SimpleAction::new("quit", None);
    {
        let app_weak = app.downgrade();
        quit_action.connect_activate(move |_, _| {
            if let Some(app) = app_weak.upgrade() {
                app.quit();
            }
        });
    }
    app.add_action(&quit_action);

    // Action: clear
    let clear_action = gio::SimpleAction::new("clear", None);
    {
        let writer = writer.clone();
        clear_action.connect_activate(move |_, _| {
            let writer = writer.clone();
            glib::MainContext::default().spawn_local(async move {
                writer.clear_all().await;
            });
        });
    }
    app.add_action(&clear_action);

    // Action: select (id: i64, paste: bool, secret: string) -> "(xbs)"
    let select_ty = VariantTy::new("(xbs)").expect("valid variant type");
    let select_action = gio::SimpleAction::new("select", Some(select_ty));
    {
        let app_clone = app.clone();
        let backend = backend.clone();
        let reader = reader.clone();
        let writer = writer.clone();
        let config = config.clone();
        let data_dir = paths.data_dir.clone();
        let popup = popup.clone();
        select_action.connect_activate(move |_, param| {
            let Some((item_id, paste_requested, secret)) =
                param.and_then(|v| v.get::<(i64, bool, String)>())
            else {
                return;
            };
            let Some(target) = popup.take_select_target(&secret) else {
                log::warn!("rejected unauthorized app.select call");
                return;
            };
            let app_clone = app_clone.clone();
            let backend = backend.clone();
            let reader = reader.clone();
            let writer = writer.clone();
            let cfg = config.borrow().clone();
            let data_dir = data_dir.clone();
            let popup = popup.clone();
            glib::MainContext::default().spawn_local(async move {
                crate::paste_flow::select_and_paste(
                    &app_clone,
                    &backend,
                    &reader,
                    &writer,
                    &cfg,
                    &data_dir,
                    item_id,
                    target,
                    paste_requested,
                    || popup.is_running(),
                )
                .await;
            });
        });
    }
    app.add_action(&select_action);

    // Action: pin (id: i64, pinned: bool, secret: string) -> "(xbs)"
    let pin_ty = VariantTy::new("(xbs)").expect("valid variant type");
    let pin_action = gio::SimpleAction::new("pin", Some(pin_ty));
    {
        let writer = writer.clone();
        let popup = popup.clone();
        pin_action.connect_activate(move |_, param| {
            let Some((id, pinned, secret)) = param.and_then(|v| v.get::<(i64, bool, String)>())
            else {
                return;
            };
            if !popup.verify_secret(&secret) {
                log::warn!("rejected unauthorized app.pin call");
                return;
            }
            let writer = writer.clone();
            glib::MainContext::default().spawn_local(async move {
                writer.set_pinned(id, pinned).await;
            });
        });
    }
    app.add_action(&pin_action);

    // Action: delete (id: i64, secret: string) -> "(xs)"
    let delete_ty = VariantTy::new("(xs)").expect("valid variant type");
    let delete_action = gio::SimpleAction::new("delete", Some(delete_ty));
    {
        let writer = writer.clone();
        let popup = popup.clone();
        delete_action.connect_activate(move |_, param| {
            let Some((id, secret)) = param.and_then(|v| v.get::<(i64, String)>()) else {
                return;
            };
            if !popup.verify_secret(&secret) {
                log::warn!("rejected unauthorized app.delete call");
                return;
            }
            let writer = writer.clone();
            glib::MainContext::default().spawn_local(async move {
                writer.delete(id).await;
            });
        });
    }
    app.add_action(&delete_action);

    // Action: set-ttl (ttl: string, secret: string) -> "(ss)"
    let ss_ty = VariantTy::new("(ss)").expect("valid variant type");
    let set_ttl_action = gio::SimpleAction::new("set-ttl", Some(ss_ty));
    {
        let config = config.clone();
        let paths = paths.clone();
        let popup = popup.clone();
        set_ttl_action.connect_activate(move |_, param| {
            let Some((s, secret)) = param.and_then(|v| v.get::<(String, String)>()) else {
                return;
            };
            if !popup.verify_secret(&secret) {
                log::warn!("rejected unauthorized app.set-ttl call");
                return;
            }
            if let Ok(ttl) = s.parse::<TtlSetting>() {
                let mut cfg = config.borrow_mut();
                cfg.ttl = ttl;
                if let Err(err) = cfg.save(&paths) {
                    log::warn!("failed to save ttl config: {err}");
                }
            }
        });
    }
    app.add_action(&set_ttl_action);

    // Action: set-paste-key (key: string, secret: string) -> "(ss)"
    let set_key_action = gio::SimpleAction::new("set-paste-key", Some(ss_ty));
    {
        let config = config.clone();
        let paths = paths.clone();
        let popup = popup.clone();
        set_key_action.connect_activate(move |_, param| {
            let Some((s, secret)) = param.and_then(|v| v.get::<(String, String)>()) else {
                return;
            };
            if !popup.verify_secret(&secret) {
                log::warn!("rejected unauthorized app.set-paste-key call");
                return;
            }
            if let Ok(pk) = s.parse::<PasteKey>() {
                let mut cfg = config.borrow_mut();
                cfg.paste_key = pk;
                if let Err(err) = cfg.save(&paths) {
                    log::warn!("failed to save paste_key config: {err}");
                }
            }
        });
    }
    app.add_action(&set_key_action);
}
