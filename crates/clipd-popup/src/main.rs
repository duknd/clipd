// SPDX-License-Identifier: GPL-3.0-or-later

//! Single-use GTK4 popup binary (`clipd-popup`) spawned by the `clipd` daemon.

mod clip_object;
mod daemon_client;
mod layer;
mod list_model;
mod popup;
mod popup_keys;
mod row;
mod settings_popover;
mod thumb_cache;
mod ui_helpers;

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

use clipd_core::{load_config_lenient, AppPaths, StoreReader};
use gtk4::gdk::Display;
use gtk4::gio::ApplicationFlags;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Application, CssProvider, STYLE_PROVIDER_PRIORITY_APPLICATION};

fn enforce_secure_umask() {
    #[cfg(unix)]
    // SAFETY: `umask` is async-signal-safe and thread-safe to call once at startup.
    unsafe {
        libc::umask(0o077);
    }
}

pub fn monotonic_ms() -> i64 {
    #[cfg(unix)]
    // SAFETY: `clock_gettime` with `CLOCK_MONOTONIC` writes a valid `timespec`.
    unsafe {
        let mut ts = std::mem::MaybeUninit::<libc::timespec>::uninit();
        if libc::clock_gettime(libc::CLOCK_MONOTONIC, ts.as_mut_ptr()) == 0 {
            let ts = ts.assume_init();
            return ts.tv_sec * 1_000 + ts.tv_nsec / 1_000_000;
        }
    }
    0
}

fn load_css() {
    let provider = CssProvider::new();
    provider.load_from_data(include_str!("../../../data/style.css"));
    if let Some(display) = Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

type PopupRuntime = (AppPaths, Rc<StoreReader>, Rc<RefCell<clipd_core::Config>>);

fn main() -> ExitCode {
    env_logger::init();
    enforce_secure_umask();
    // The daemon hands the session secret over a stdin pipe; a TTY means a manual launch,
    // which would otherwise block forever waiting for input.
    // SAFETY: `isatty` only inspects file descriptor 0.
    if unsafe { libc::isatty(libc::STDIN_FILENO) } == 1 {
        eprintln!("clipd-popup is started by the clipd daemon; run `clipd --toggle` instead.");
        return ExitCode::FAILURE;
    }
    daemon_client::init_secret_from_stdin();

    let toggle_ts_ms = std::env::var("CLIPD_TOGGLE_TS_MS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok());

    let app = Application::builder()
        .application_id("io.github.duknd.ClipdPopup")
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();

    let runtime: Rc<RefCell<Option<PopupRuntime>>> = Rc::new(RefCell::new(None));

    {
        let runtime = runtime.clone();
        app.connect_startup(move |app| {
            load_css();
            let res = (|| -> Result<_, String> {
                let paths = AppPaths::from_env().map_err(|e| e.to_string())?;
                paths.ensure_dirs().map_err(|e| e.to_string())?;
                let reader = Rc::new(StoreReader::open(&paths).map_err(|e| e.to_string())?);
                let (cfg, _) = load_config_lenient(&paths.config_path);
                Ok((paths, reader, Rc::new(RefCell::new(cfg))))
            })();
            match res {
                Ok(rt) => *runtime.borrow_mut() = Some(rt),
                Err(err) => {
                    log::error!("clipd-popup startup failed: {err}");
                    app.quit();
                }
            }
        });
    }

    {
        let runtime = runtime.clone();
        app.connect_activate(move |app| {
            let Some((paths, reader, config)) = runtime.borrow().clone() else {
                app.quit();
                return;
            };
            popup::present_popup(app, paths, reader, config, toggle_ts_ms, monotonic_ms);
        });
    }

    let exit = app.run_with_args::<&str>(&[]);
    if exit == glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
