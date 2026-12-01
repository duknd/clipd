// SPDX-License-Identifier: GPL-3.0-or-later

//! TOML configuration loading and atomic `0600` persistence.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::paths::{write_atomic_0600, AppPaths};
use crate::ttl::TtlSetting;

/// Default key combination used to paste into non-terminal windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PasteKey {
    #[default]
    #[serde(rename = "ctrl-v")]
    CtrlV,
    #[serde(rename = "ctrl-shift-v")]
    CtrlShiftV,
    #[serde(rename = "shift-insert")]
    ShiftInsert,
}

impl PasteKey {
    /// Return canonical string representation matching TOML config.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CtrlV => "ctrl-v",
            Self::CtrlShiftV => "ctrl-shift-v",
            Self::ShiftInsert => "shift-insert",
        }
    }
}

impl std::str::FromStr for PasteKey {
    type Err = ();

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s {
            "ctrl-v" => Ok(Self::CtrlV),
            "ctrl-shift-v" => Ok(Self::CtrlShiftV),
            "shift-insert" => Ok(Self::ShiftInsert),
            _ => Err(()),
        }
    }
}

/// UI color theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// User configuration stored at `$XDG_CONFIG_HOME/clipd/config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub ttl: TtlSetting,
    pub paste_key: PasteKey,
    pub terminal_apps: Vec<String>,
    pub theme: Theme,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ttl: TtlSetting::default(),
            paste_key: PasteKey::default(),
            terminal_apps: default_terminal_apps(),
            theme: Theme::default(),
        }
    }
}

impl Config {
    /// Load config from `path`, returning `Config::default()` if the file does not exist.
    pub fn load_or_default(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(content) => Ok(toml::from_str(&content)?),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err.into()),
        }
    }

    /// Serialize config as TOML and write atomically with `0600` permissions.
    pub fn save(&self, paths: &AppPaths) -> Result<()> {
        let encoded = toml::to_string_pretty(self)?;
        write_atomic_0600(&paths.config_path, encoded.as_bytes())
    }
}

/// Load `config.toml` leniently: on parse/read error, log warning, return `(Config::default(), Some(msg))`,
/// and leave the user's file untouched.
pub fn load_config_lenient(path: &Path) -> (Config, Option<String>) {
    match Config::load_or_default(path) {
        Ok(cfg) => (cfg, None),
        Err(err) => {
            log::warn!("config.toml lỗi, đang dùng cấu hình mặc định: {err}");
            (
                Config::default(),
                Some(format!(
                    "config.toml lỗi, đang dùng cấu hình mặc định: {err}"
                )),
            )
        }
    }
}

fn default_terminal_apps() -> Vec<String> {
    [
        "gnome-terminal-server",
        "Gnome-terminal",
        "org.gnome.Terminal",
        "org.gnome.Console",
        "kgx",
        "konsole",
        "org.kde.konsole",
        "kitty",
        "Alacritty",
        "foot",
        "footclient",
        "org.wezfurlong.wezterm",
        "wezterm",
        "tilix",
        "com.gexperts.Tilix",
        "xterm",
        "XTerm",
        "ptyxis",
        "org.gnome.Ptyxis",
        "com.mitchellh.ghostty",
        "xfce4-terminal",
        "terminator",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}
