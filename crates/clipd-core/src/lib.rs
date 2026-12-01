// SPDX-License-Identifier: GPL-3.0-or-later

//! Core domain types, storage, search, and settings for `clipd`.
//!
//! This crate intentionally has zero GUI or display-server dependencies so it
//! can be tested headlessly in any environment.

/// Application ID used for D-Bus, desktop entry, and GTK application registration.
pub const APP_ID: &str = "io.github.duknd.Clipd";

/// Application version from Cargo package metadata.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_id_matches_reverse_dns() {
        assert_eq!(APP_ID, "io.github.duknd.Clipd");
        assert!(!VERSION.is_empty());
    }
}
