// SPDX-License-Identifier: GPL-3.0-or-later

mod app;
mod app_actions;
mod backend;
mod cli;
mod ingest;
mod notify;
mod paste_flow;
mod popup_spawn;
mod setup;
mod terminal_match;
mod toggle_remote;
mod tray;
mod tray_menu;

use std::env;
use std::process::ExitCode;

use cli::{parse_args, CliAction, HELP_TEXT};

fn main() -> ExitCode {
    // Warnings explain auto-paste fallbacks in the journal without RUST_LOG.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let args: Vec<String> = env::args().skip(1).collect();
    let action = match parse_args(&args) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("error: {msg}\n\n{HELP_TEXT}");
            return ExitCode::FAILURE;
        }
    };

    match action {
        CliAction::Version => {
            println!("clipd {}", clipd_core::VERSION);
            ExitCode::SUCCESS
        }
        CliAction::Help => {
            print!("{HELP_TEXT}");
            ExitCode::SUCCESS
        }
        CliAction::Toggle => {
            if toggle_remote::try_remote_toggle() {
                return ExitCode::SUCCESS;
            }
            app::run_daemon_app(false)
        }
        CliAction::Daemon => app::run_daemon_app(true),
        CliAction::Quit => {
            let _ = toggle_remote::try_remote_action("quit");
            ExitCode::SUCCESS
        }
        CliAction::Clear => {
            if toggle_remote::try_remote_action("clear") {
                return ExitCode::SUCCESS;
            }
            match clipd_core::AppPaths::from_env()
                .and_then(|p| clipd_core::StoreWriter::open(&p))
                .and_then(|mut w| w.clear_all())
            {
                Ok(_) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("clear failed: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        CliAction::Setup => match clipd_core::AppPaths::from_env().map(|p| setup::run_setup(&p)) {
            Ok(Ok(())) => ExitCode::SUCCESS,
            Ok(Err(e)) => {
                eprintln!("setup failed: {e}");
                ExitCode::FAILURE
            }
            Err(e) => {
                eprintln!("setup failed: {e}");
                ExitCode::FAILURE
            }
        },
        CliAction::Unsetup => {
            match clipd_core::AppPaths::from_env().map(|p| setup::run_unsetup(&p)) {
                Ok(Ok(())) => ExitCode::SUCCESS,
                Ok(Err(e)) => {
                    eprintln!("unsetup failed: {e}");
                    ExitCode::FAILURE
                }
                Err(e) => {
                    eprintln!("unsetup failed: {e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}
