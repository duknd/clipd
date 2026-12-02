// SPDX-License-Identifier: GPL-3.0-or-later

//! Headless `gio::Application` daemon lifecycle and background workers.

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

use clipd_core::{load_config_lenient, AppPaths, StoreReader, APP_ID};
use gio::prelude::*;
use gio::{Application, ApplicationFlags};

use crate::app_actions::register_actions;
use crate::backend::detect::{detect_session, SessionKind};
use crate::backend::{datactl, gnome, x11, Backend, BackendEvent};
use crate::ingest::WriterHandle;
use crate::notify::notify_message;
use crate::popup_spawn::PopupManager;
use crate::setup::{has_setup_marker, run_setup};

/// Restrict default file creation permissions to owner-only (`0700`/`0600`) at startup.
pub fn enforce_secure_umask() {
    #[cfg(unix)]
    // SAFETY: `umask` is async-signal-safe and thread-safe to call once at startup.
    unsafe {
        libc::umask(0o077);
    }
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
            if let Some(rt) = state.borrow().as_ref() {
                rt.popup.toggle(&rt.backend, None);
            }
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
                if let Some(rt) = state.borrow().as_ref() {
                    rt.popup.toggle(&rt.backend, token);
                }
            }
            0
        });
    }

    let exit = app.run();
    if let Some(rt) = state.borrow_mut().take() {
        rt.popup.terminate_if_running();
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
    popup: PopupManager,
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

        let popup = PopupManager::new();
        register_actions(app, &backend, &reader, &writer, &config, &paths, &popup);
        crate::tray::start(app);

        let _hold = app.hold();
        Ok(Self {
            backend,
            writer,
            popup,
            _hold,
        })
    }
}
