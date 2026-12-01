// SPDX-License-Identifier: GPL-3.0-or-later

//! Core domain types, storage, search, and settings for `clipd`.
//!
//! This crate intentionally has zero GUI or display-server dependencies so it
//! can be tested headlessly in any environment.

pub mod config;
pub mod error;
pub mod fold;
pub mod item;
pub mod limits;
pub mod paths;
pub mod schema;
pub mod search;
pub mod store_reader;
pub mod store_writer;
pub mod ttl;

pub use config::{load_config_lenient, Config, PasteKey, Theme};
pub use error::{ClipdError, Result};
pub use fold::{fold, make_preview};
pub use item::{InsertOutcome, ItemDetail, ItemKind, ItemSummary, NewImageItem};
pub use paths::AppPaths;
pub use search::search_items;
pub use store_reader::StoreReader;
pub use store_writer::StoreWriter;
pub use ttl::{purge_expired, TtlSetting};

/// Application ID used for D-Bus, desktop entry, and GTK application registration.
pub const APP_ID: &str = "io.github.duknd.Clipd";

/// Application version from Cargo package metadata.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Return current Unix timestamp in seconds.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_id_matches_reverse_dns() {
        assert_eq!(APP_ID, "io.github.duknd.Clipd");
        assert!(!VERSION.is_empty());
    }
}
