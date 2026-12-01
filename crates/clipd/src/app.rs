// SPDX-License-Identifier: GPL-3.0-or-later

//! Headless `gio::Application` daemon lifecycle, D-Bus action routing, and popup spawning.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode};
use std::rc::Rc;

use clipd_core::{load_config_lenient, AppPaths, PasteKey, StoreReader, TtlSetting, APP_ID};
use gio::prelude::*;
use gio::{Application, ApplicationFlags};
use glib::VariantTy;

use crate::backend::detect::{detect_session, SessionKind};
use crate::backend::{datactl, gnome, x11, Backend, BackendEvent, Target};
use crate::ingest::WriterHandle;
use crate::notify::notify_message;
use crate::setup::{has_setup_marker, run_setup};

/// Restrict default file creation permissions to owner-only (`0700`/`0600`) at startup.
pub fn enforce_secure_umask() {
    #[cfg(unix)]
    // SAFETY: `umask` is async-signal-safe and thread-safe to call once at startup.
    unsafe {
        libc::umask(0o077);
    }
}

fn monotonic_ms() -> i64 {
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

pub fn run_daemon_app(start_hidden: bool) -> ExitCode {
    enforce_secure_umask();

    let app = Application::builder()
        .application_id(APP_ID)
        .flags(ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    let state: Rc<RefCell<Option<AppRuntime>>> = Rc::new(RefCell::new(None));

    {
        let state = state.clone();
        app.connect_startup(move |app| match AppRuntime::init(app) {
            Ok(rt) => {
                *state.borrow_mut() = Some(rt);
            }
            Err(err) => {
                log::error!("failed to initialize clipd runtime: {err}");
                app.quit();
            }
        });
    }

    {
        let state = state.clone();
        app.connect_activate(move |_| {
            toggle_popup(&state, None);
        });
    }

    {
        let state = state.clone();
        app.connect_command_line(move |app, cmd| {
            let args: Vec<String> = cmd
                .arguments()
                .into_iter()
                .skip(1)
                .filter_map(|s| s.into_string().ok())
                .collect();

            if args.iter().any(|a| a == "--quit") {
                app.quit();
                return 0;
            }

            if args.iter().any(|a| a == "--clear") {
                if let Some(rt) = state.borrow().as_ref() {
                    let writer = rt.writer.clone();
                    glib::MainContext::default().spawn_local(async move {
                        writer.clear_all().await;
                    });
                }
                return 0;
            }

            let is_daemon =
                args.iter().any(|a| a == "--daemon") || (start_hidden && args.is_empty());
            if !is_daemon {
                let token = cmd
                    .getenv("XDG_ACTIVATION_TOKEN")
                    .or_else(|| cmd.getenv("DESKTOP_STARTUP_ID"))
                    .map(|s| s.to_string())
                    .filter(|s| !s.trim().is_empty());
                toggle_popup(&state, token);
            }
            0
        });
    }

    let exit = app.run();
    if let Some(rt) = state.borrow_mut().take() {
        rt.kill_popup_if_running();
        rt.backend.shutdown();
        rt.writer.shutdown();
    }
    if exit == glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

struct AppRuntime {
    backend: Backend,
    writer: WriterHandle,
    popup_child: Rc<RefCell<Option<Child>>>,
    current_target: Rc<RefCell<Option<Target>>>,
    _hold: gio::ApplicationHoldGuard,
}

impl AppRuntime {
    fn init(app: &Application) -> Result<Self, String> {
        let paths = AppPaths::from_env().map_err(|e| e.to_string())?;
        paths.ensure_dirs().map_err(|e| e.to_string())?;

        // First-run desktop integration setup (idempotent)
        if !has_setup_marker(&paths) {
            if let Err(err) = run_setup(&paths) {
                log::warn!("first-run setup warning: {err}");
            } else if detect_session() == SessionKind::GnomeWayland {
                notify_message(
                    app,
                    "clipd",
                    "Đăng xuất một lần để kích hoạt phím tắt Super+V",
                );
            }
        }

        let (loaded_cfg, cfg_err) = load_config_lenient(&paths.config_path);
        if let Some(msg) = cfg_err {
            notify_message(app, "clipd", &msg);
        }
        let config = Rc::new(RefCell::new(loaded_cfg));

        let writer = WriterHandle::spawn(paths.clone(), None).map_err(|e| e.to_string())?;
        let reader = Rc::new(StoreReader::open(&paths).map_err(|e| e.to_string())?);

        // Initial TTL purge at startup
        {
            let writer = writer.clone();
            let ttl = config.borrow().ttl;
            glib::MainContext::default().spawn_local(async move {
                let _ = writer.purge_expired(ttl).await;
            });
        }

        // Periodic TTL purge every 10 minutes
        {
            let writer = writer.clone();
            let config = config.clone();
            glib::timeout_add_seconds_local(600, move || {
                let writer = writer.clone();
                let ttl = config.borrow().ttl;
                glib::MainContext::default().spawn_local(async move {
                    let _ = writer.purge_expired(ttl).await;
                });
                glib::ControlFlow::Continue
            });
        }

        let (events_tx, events_rx) = async_channel::unbounded::<BackendEvent>();
        let backend = match detect_session() {
            SessionKind::X11 => Backend::X11(x11::spawn(events_tx).map_err(|e| e.to_string())?),
            SessionKind::GnomeWayland => Backend::Gnome(gnome::GnomeBackend::start(events_tx)),
            SessionKind::WaylandDataControl => {
                Backend::DataCtl(datactl::spawn(events_tx).map_err(|e| e.to_string())?)
            }
            SessionKind::Unsupported => {
                return Err("no supported X11 or Wayland session detected".into());
            }
        };

        // Forward backend events to ingest worker and notify once on persistent unavailability
        {
            let writer = writer.clone();
            let app = app.clone();
            glib::MainContext::default().spawn_local(async move {
                let mut warned = false;
                while let Ok(ev) = events_rx.recv().await {
                    match ev {
                        BackendEvent::Changed(content) => writer.ingest(content),
                        BackendEvent::Unavailable(reason) => {
                            log::warn!("clipboard backend unavailable: {reason}");
                            if !warned {
                                warned = true;
                                notify_message(&app, "clipd", &reason);
                            }
                        }
                        BackendEvent::Available => {
                            warned = false;
                            log::info!("clipboard backend available");
                        }
                    }
                }
            });
        }

        let popup_child: Rc<RefCell<Option<Child>>> = Rc::new(RefCell::new(None));
        let current_target: Rc<RefCell<Option<Target>>> = Rc::new(RefCell::new(None));

        // Action: toggle
        let toggle_action = gio::SimpleAction::new("toggle", None);
        {
            let backend = backend.clone();
            let popup_child = popup_child.clone();
            let current_target = current_target.clone();
            toggle_action.connect_activate(move |_, _| {
                toggle_popup_parts(&backend, &popup_child, &current_target, None);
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

        // Action: select (id: i64, paste: bool) -> "(xb)"
        let select_ty = VariantTy::new("(xb)").expect("valid variant type");
        let select_action = gio::SimpleAction::new("select", Some(select_ty));
        {
            let app_clone = app.clone();
            let backend = backend.clone();
            let reader = reader.clone();
            let writer = writer.clone();
            let config = config.clone();
            let data_dir = paths.data_dir.clone();
            let current_target = current_target.clone();
            let popup_child = popup_child.clone();
            select_action.connect_activate(move |_, param| {
                let Some((item_id, paste_requested)) = param.and_then(|v| v.get::<(i64, bool)>())
                else {
                    return;
                };
                let app_clone = app_clone.clone();
                let backend = backend.clone();
                let reader = reader.clone();
                let writer = writer.clone();
                let cfg = config.borrow().clone();
                let data_dir = data_dir.clone();
                let target = current_target.borrow().clone();
                let popup_child = popup_child.clone();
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
                        || is_child_running(&popup_child),
                    )
                    .await;
                });
            });
        }
        app.add_action(&select_action);

        // Action: pin (id: i64, pinned: bool) -> "(xb)"
        let pin_ty = VariantTy::new("(xb)").expect("valid variant type");
        let pin_action = gio::SimpleAction::new("pin", Some(pin_ty));
        {
            let writer = writer.clone();
            pin_action.connect_activate(move |_, param| {
                let Some((id, pinned)) = param.and_then(|v| v.get::<(i64, bool)>()) else {
                    return;
                };
                let writer = writer.clone();
                glib::MainContext::default().spawn_local(async move {
                    writer.set_pinned(id, pinned).await;
                });
            });
        }
        app.add_action(&pin_action);

        // Action: delete (id: i64) -> "x"
        let delete_action = gio::SimpleAction::new("delete", Some(VariantTy::INT64));
        {
            let writer = writer.clone();
            delete_action.connect_activate(move |_, param| {
                let Some(id) = param.and_then(|v| v.get::<i64>()) else {
                    return;
                };
                let writer = writer.clone();
                glib::MainContext::default().spawn_local(async move {
                    writer.delete(id).await;
                });
            });
        }
        app.add_action(&delete_action);

        // Action: set-ttl (ttl: string) -> "s"
        let set_ttl_action = gio::SimpleAction::new("set-ttl", Some(VariantTy::STRING));
        {
            let config = config.clone();
            let paths = paths.clone();
            set_ttl_action.connect_activate(move |_, param| {
                let Some(s) = param.and_then(|v| v.get::<String>()) else {
                    return;
                };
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

        // Action: set-paste-key (key: string) -> "s"
        let set_key_action = gio::SimpleAction::new("set-paste-key", Some(VariantTy::STRING));
        {
            let config = config.clone();
            let paths = paths.clone();
            set_key_action.connect_activate(move |_, param| {
                let Some(s) = param.and_then(|v| v.get::<String>()) else {
                    return;
                };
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

        let _hold = app.hold();
        Ok(Self {
            backend,
            writer,
            popup_child,
            current_target,
            _hold,
        })
    }

    fn kill_popup_if_running(&self) {
        if let Some(mut child) = self.popup_child.borrow_mut().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn is_child_running(slot: &Rc<RefCell<Option<Child>>>) -> bool {
    let mut guard = slot.borrow_mut();
    let Some(child) = guard.as_mut() else {
        return false;
    };
    match child.try_wait() {
        Ok(None) => true,
        Ok(Some(_)) | Err(_) => {
            *guard = None;
            false
        }
    }
}

fn resolve_popup_bin() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("clipd-popup");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    PathBuf::from("clipd-popup")
}

fn toggle_popup(state: &Rc<RefCell<Option<AppRuntime>>>, token: Option<String>) {
    let Some((backend, popup_child, current_target)) = state.borrow().as_ref().map(|r| {
        (
            r.backend.clone(),
            r.popup_child.clone(),
            r.current_target.clone(),
        )
    }) else {
        return;
    };
    toggle_popup_parts(&backend, &popup_child, &current_target, token);
}

fn toggle_popup_parts(
    backend: &Backend,
    popup_child: &Rc<RefCell<Option<Child>>>,
    current_target: &Rc<RefCell<Option<Target>>>,
    token: Option<String>,
) {
    if is_child_running(popup_child) {
        if let Some(mut child) = popup_child.borrow_mut().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        return;
    }

    let toggle_ts = monotonic_ms();
    let backend = backend.clone();
    let popup_child = popup_child.clone();
    let current_target = current_target.clone();
    glib::MainContext::default().spawn_local(async move {
        let target = backend.capture_target().await;
        *current_target.borrow_mut() = target;

        let mut cmd = Command::new(resolve_popup_bin());
        cmd.env("CLIPD_TOGGLE_TS_MS", toggle_ts.to_string());
        if std::env::var_os("GSK_RENDERER").is_none() {
            cmd.env("GSK_RENDERER", "cairo");
        }
        if let Some(tok) = token {
            cmd.env("XDG_ACTIVATION_TOKEN", &tok);
            cmd.env("DESKTOP_STARTUP_ID", &tok);
        }

        match cmd.spawn() {
            Ok(child) => {
                *popup_child.borrow_mut() = Some(child);
            }
            Err(err) => {
                log::error!("failed to spawn clipd-popup: {err}");
            }
        }
    });
}
