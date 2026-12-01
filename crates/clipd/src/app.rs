// SPDX-License-Identifier: GPL-3.0-or-later

//! GTK4 `Application` lifecycle, daemon mode, action routing, and background workers.

#[cfg(feature = "gui")]
use std::cell::RefCell;
#[cfg(feature = "gui")]
use std::rc::Rc;

#[cfg(feature = "gui")]
use clipd_core::{AppPaths, StoreReader, APP_ID};
#[cfg(feature = "gui")]
use gtk4::gdk::Display;
#[cfg(feature = "gui")]
use gtk4::gio::{self, ApplicationFlags};
#[cfg(feature = "gui")]
use gtk4::glib;
#[cfg(feature = "gui")]
use gtk4::prelude::*;
#[cfg(feature = "gui")]
use gtk4::{Application, CssProvider, STYLE_PROVIDER_PRIORITY_APPLICATION};

#[cfg(feature = "gui")]
use crate::backend::detect::{detect_session, SessionKind};
#[cfg(feature = "gui")]
use crate::backend::{datactl, gnome, x11, Backend, BackendEvent};
#[cfg(feature = "gui")]
use crate::ingest::WriterHandle;
#[cfg(feature = "gui")]
use crate::notify::notify_message;
#[cfg(feature = "gui")]
use crate::setup::{has_setup_marker, run_setup};
#[cfg(feature = "gui")]
use crate::ui::popup::PopupWindow;

/// Restrict default file creation permissions to owner-only (`0700`/`0600`) at startup.
pub fn enforce_secure_umask() {
    #[cfg(unix)]
    // SAFETY: `umask` is async-signal-safe and thread-safe to call once at startup.
    unsafe {
        libc::umask(0o077);
    }
}

#[cfg(feature = "gui")]
pub fn run_gtk_app(start_hidden: bool) -> std::process::ExitCode {
    enforce_secure_umask();

    let app = Application::builder()
        .application_id(APP_ID)
        .flags(ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    let state: Rc<RefCell<Option<AppRuntime>>> = Rc::new(RefCell::new(None));

    {
        let state = state.clone();
        app.connect_startup(move |app| {
            load_css();
            match AppRuntime::init(app) {
                Ok(rt) => {
                    *state.borrow_mut() = Some(rt);
                }
                Err(err) => {
                    log::error!("failed to initialize clipd runtime: {err}");
                    app.quit();
                }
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
                    let popup = rt.popup.clone();
                    glib::MainContext::default().spawn_local(async move {
                        writer.clear_all().await;
                        popup.refresh_if_visible();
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
        rt.backend.shutdown();
        rt.writer.shutdown();
    }
    if exit == glib::ExitCode::SUCCESS {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

#[cfg(feature = "gui")]
struct AppRuntime {
    backend: Backend,
    writer: WriterHandle,
    popup: PopupWindow,
    _hold: gio::ApplicationHoldGuard,
}

#[cfg(feature = "gui")]
impl AppRuntime {
    fn init(app: &Application) -> Result<Self, String> {
        let paths = AppPaths::from_env().map_err(|e| e.to_string())?;
        paths.ensure_dirs().map_err(|e| e.to_string())?;

        // First-run desktop integration setup (idempotent)
        if !has_setup_marker(&paths) {
            if let Err(err) = run_setup(&paths) {
                log::warn!("first-run setup warning: {err}");
            } else if detect_session() == SessionKind::GnomeWayland {
                let app_gio: gio::Application = app.clone().upcast();
                notify_message(
                    &app_gio,
                    "clipd",
                    "Đăng xuất một lần để kích hoạt phím tắt Super+V",
                );
            }
        }

        let (loaded_cfg, cfg_err) = crate::cli::load_config_lenient(&paths.config_path);
        if let Some(msg) = cfg_err {
            let app_gio: gio::Application = app.clone().upcast();
            notify_message(&app_gio, "clipd", &msg);
        }
        let config = Rc::new(RefCell::new(loaded_cfg));

        let (change_tx, change_rx) = async_channel::unbounded::<()>();
        let writer =
            WriterHandle::spawn(paths.clone(), Some(change_tx)).map_err(|e| e.to_string())?;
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
            let app_gio: gio::Application = app.clone().upcast();
            glib::MainContext::default().spawn_local(async move {
                let mut warned = false;
                while let Ok(ev) = events_rx.recv().await {
                    match ev {
                        BackendEvent::Changed(content) => writer.ingest(content),
                        BackendEvent::Unavailable(reason) => {
                            log::warn!("clipboard backend unavailable: {reason}");
                            if !warned {
                                warned = true;
                                notify_message(&app_gio, "clipd", &reason);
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

        let popup_slot: Rc<RefCell<Option<PopupWindow>>> = Rc::new(RefCell::new(None));
        let on_select = {
            let app_gio: gio::Application = app.clone().upcast();
            let backend = backend.clone();
            let reader = reader.clone();
            let writer = writer.clone();
            let config = config.clone();
            let data_dir = paths.data_dir.clone();
            let popup_slot = popup_slot.clone();
            Rc::new(
                move |summary: clipd_core::ItemSummary, target, paste_requested: bool| {
                    let app_gio = app_gio.clone();
                    let backend = backend.clone();
                    let reader = reader.clone();
                    let writer = writer.clone();
                    let cfg = config.borrow().clone();
                    let data_dir = data_dir.clone();
                    let popup_slot = popup_slot.clone();
                    glib::MainContext::default().spawn_local(async move {
                        crate::paste_flow::select_and_paste(
                            &app_gio,
                            &backend,
                            &reader,
                            &writer,
                            &cfg,
                            &data_dir,
                            summary,
                            target,
                            paste_requested,
                            || {
                                if let Some(p) = popup_slot.borrow().as_ref() {
                                    p.hide();
                                }
                            },
                            || {
                                popup_slot
                                    .borrow()
                                    .as_ref()
                                    .is_some_and(PopupWindow::is_active)
                            },
                        )
                        .await;
                    });
                },
            )
        };

        let popup = PopupWindow::new(app, paths, reader, writer.clone(), config, on_select);
        *popup_slot.borrow_mut() = Some(popup.clone());

        // Refresh open popup when store updates
        {
            let popup = popup.clone();
            glib::MainContext::default().spawn_local(async move {
                while change_rx.recv().await.is_ok() {
                    popup.refresh_if_visible();
                }
            });
        }

        // Register `app.toggle`, `app.quit`, and `app.clear` GActions
        let toggle_action = gio::SimpleAction::new("toggle", None);
        {
            let backend = backend.clone();
            let popup = popup.clone();
            toggle_action.connect_activate(move |_, _| {
                let backend = backend.clone();
                let popup = popup.clone();
                glib::MainContext::default().spawn_local(async move {
                    if popup.is_visible() {
                        popup.hide();
                    } else {
                        let target = backend.capture_target().await;
                        popup.present_with_target(target, None);
                    }
                });
            });
        }
        app.add_action(&toggle_action);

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

        let clear_action = gio::SimpleAction::new("clear", None);
        {
            let writer = writer.clone();
            let popup = popup.clone();
            clear_action.connect_activate(move |_, _| {
                let writer = writer.clone();
                let popup = popup.clone();
                glib::MainContext::default().spawn_local(async move {
                    writer.clear_all().await;
                    popup.refresh_if_visible();
                });
            });
        }
        app.add_action(&clear_action);

        let _hold = app.hold();
        Ok(Self {
            backend,
            writer,
            popup,
            _hold,
        })
    }
}

#[cfg(feature = "gui")]
fn toggle_popup(state: &Rc<RefCell<Option<AppRuntime>>>, token: Option<String>) {
    let Some((backend, popup)) = state
        .borrow()
        .as_ref()
        .map(|r| (r.backend.clone(), r.popup.clone()))
    else {
        return;
    };
    glib::MainContext::default().spawn_local(async move {
        if popup.is_visible() {
            popup.hide();
        } else {
            let target = backend.capture_target().await;
            popup.present_with_target(target, token.as_deref());
        }
    });
}

#[cfg(feature = "gui")]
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

#[cfg(not(feature = "gui"))]
pub fn run_gtk_app(_start_hidden: bool) -> std::process::ExitCode {
    enforce_secure_umask();
    log::error!("clipd was built without the `gui` feature (libgtk-4-dev required)");
    std::process::ExitCode::FAILURE
}
