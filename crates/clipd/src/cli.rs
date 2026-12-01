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

#[cfg(test)]
mod tests {
    use super::*;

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
