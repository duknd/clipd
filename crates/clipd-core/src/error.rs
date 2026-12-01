// SPDX-License-Identifier: GPL-3.0-or-later

//! Error types for `clipd-core`.

use thiserror::Error;

/// Unified error type for storage, configuration, and validation operations.
#[derive(Debug, Error)]
pub enum ClipdError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("TOML parse error: {0}")]
    TomlDe(#[from] toml::de::Error),

    #[error("TOML serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),

    #[error("invalid path or home directory unavailable")]
    MissingHomeDir,

    #[error("invalid database state: {0}")]
    InvalidData(String),
}

pub type Result<T> = std::result::Result<T, ClipdError>;
