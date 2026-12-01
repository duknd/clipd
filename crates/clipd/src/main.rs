// SPDX-License-Identifier: GPL-3.0-or-later

mod backend;
mod ingest;

use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    env_logger::init();

    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("clipd {}", clipd_core::VERSION);
        return ExitCode::SUCCESS;
    }

    log::info!(
        "clipd {} ({}) starting (not yet implemented)",
        clipd_core::VERSION,
        clipd_core::APP_ID
    );
    ExitCode::SUCCESS
}
