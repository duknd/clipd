// SPDX-License-Identifier: GPL-3.0-or-later

mod app;
mod backend;
mod cli;
mod ingest;
mod notify;
mod paste_flow;
mod setup;
mod terminal_match;
mod toggle_remote;
mod ui;

use std::env;
use std::process::ExitCode;

use cli::{parse_args, CliAction, HELP_TEXT};

fn main() -> ExitCode {
    env_logger::init();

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
            app::run_gtk_app(false)
        }
        CliAction::Daemon => app::run_gtk_app(true),
        CliAction::Quit | CliAction::Clear => app::run_gtk_app(true),
        CliAction::Setup => {
            match clipd_core::AppPaths::from_env().and_then(|p| Ok(setup::run_setup(&p))) {
                Ok(Ok(())) => ExitCode::SUCCESS,
                Ok(Err(e)) => {
                    eprintln!("setup failed: {e}");
                    ExitCode::FAILURE
                }
                Err(e) => {
                    eprintln!("setup failed: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        CliAction::Unsetup => {
            match clipd_core::AppPaths::from_env().and_then(|p| Ok(setup::run_unsetup(&p))) {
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
