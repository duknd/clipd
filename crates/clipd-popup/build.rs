// SPDX-License-Identifier: GPL-3.0-or-later

fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_LAYER_SHELL");
    if std::env::var_os("CARGO_FEATURE_LAYER_SHELL").is_some() {
        // Ensure libgtk4-layer-shell appears before libgtk-4 and libwayland-client in DT_NEEDED.
        println!("cargo:rustc-link-arg-bins=-Wl,--no-as-needed,-lgtk4-layer-shell,--as-needed");
    }
}
