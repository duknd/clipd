// SPDX-License-Identifier: GPL-3.0-or-later

//! Command-line argument parsing for `clipd`.

/// Parsed CLI command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliAction {
    Daemon,
    Toggle,
    Quit,
    Clear,
    Setup,
    Unsetup,
    Version,
    Help,
}

pub const HELP_TEXT: &str = "\
clipd - Lightweight Linux clipboard history manager

USAGE:
    clipd [OPTION]

OPTIONS:
    --daemon     Run background clipboard watcher daemon
    --toggle     Toggle the clipboard history popup (starts daemon if needed)
    --quit       Stop the running daemon
    --clear      Clear all unpinned history items
    --setup      Configure desktop integration (GNOME extension & keybindings)
    --unsetup    Restore original keybindings and disable extension
    -V, --version  Print version information
    -h, --help     Print this help message
";

/// Parse CLI arguments (excluding argv[0]). Defaults to `--toggle` when no flags are passed.
pub fn parse_args(args: &[String]) -> Result<CliAction, String> {
    if args.is_empty() {
        return Ok(CliAction::Toggle);
    }
    if args.len() > 1 {
        return Err(format!("unexpected extra argument: {}", args[1]));
    }
    match args[0].as_str() {
        "--daemon" => Ok(CliAction::Daemon),
        "--toggle" => Ok(CliAction::Toggle),
        "--quit" => Ok(CliAction::Quit),
        "--clear" => Ok(CliAction::Clear),
        "--setup" => Ok(CliAction::Setup),
        "--unsetup" => Ok(CliAction::Unsetup),
        "--version" | "-V" => Ok(CliAction::Version),
        "--help" | "-h" => Ok(CliAction::Help),
        other => Err(format!("unknown option: {other}")),
    }
}

/// Load `config.toml` leniently: on parse/read error, log warning, return `(Config::default(), Some(msg))`,
/// and leave the user's file untouched.
pub fn load_config_lenient(path: &std::path::Path) -> (clipd_core::Config, Option<String>) {
    match clipd_core::Config::load_or_default(path) {
        Ok(cfg) => (cfg, None),
        Err(err) => {
            log::warn!("config.toml lỗi, đang dùng cấu hình mặc định: {err}");
            (
                clipd_core::Config::default(),
                Some(format!(
                    "config.toml lỗi, đang dùng cấu hình mặc định: {err}"
                )),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn lenient_config_returns_default_without_overwriting_invalid_file() {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("clipd-cfg-test-{}-{uniq}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        let cfg_path = dir.join("config.toml");
        let raw = "ttl = \"2h\"\n";
        fs::write(&cfg_path, raw).expect("write bad config");

        let (cfg, err) = load_config_lenient(&cfg_path);
        assert_eq!(cfg, clipd_core::Config::default());
        assert!(err.is_some());
        assert_eq!(fs::read_to_string(&cfg_path).expect("read"), raw);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_all_supported_flags() {
        assert_eq!(parse_args(&[]), Ok(CliAction::Toggle));
        assert_eq!(parse_args(&["--daemon".into()]), Ok(CliAction::Daemon));
        assert_eq!(parse_args(&["--toggle".into()]), Ok(CliAction::Toggle));
        assert_eq!(parse_args(&["--quit".into()]), Ok(CliAction::Quit));
        assert_eq!(parse_args(&["--clear".into()]), Ok(CliAction::Clear));
        assert_eq!(parse_args(&["--setup".into()]), Ok(CliAction::Setup));
        assert_eq!(parse_args(&["--unsetup".into()]), Ok(CliAction::Unsetup));
        assert_eq!(parse_args(&["-V".into()]), Ok(CliAction::Version));
        assert_eq!(parse_args(&["-h".into()]), Ok(CliAction::Help));
        assert!(parse_args(&["--bogus".into()]).is_err());
    }
}
