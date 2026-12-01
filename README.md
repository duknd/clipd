# clipd

> Pre-alpha: workspace scaffolded; core storage, backends, and GTK4 popup UI are under active development.

Lightweight Linux clipboard history manager (`Win+V` style) built with Rust and GTK4.

## Goals

- **Fast & lightweight:** < 40 MB idle RAM, < 100 ms hotkey-to-popup latency.
- **Broad DE support:** GNOME 42+ (Wayland & X11), KDE Plasma 6 (Wayland), Hyprland, Sway, and X11 window managers.
- **Persistent history:** SQLite-backed history with TTL cleanup, permanent pins, accent-insensitive search, and image support.
- **Auto-paste:** Smart paste into target windows with terminal-aware shortcuts and safe fallback.

## Workspace Layout

- `crates/clipd-core`: Pure Rust core library (storage, search, settings) with no GUI or display-server dependencies.
- `crates/clipd`: Main application binary (GTK4 UI and clipboard backends).
- `extension/`: GNOME Shell extension (`clipd@duknd.github.io`, GNOME 42+).
- `packaging/`: Packaging scripts and metadata (`.deb`, `.rpm`, AUR, tarball).
- `data/`: Desktop entry, D-Bus service, autostart, and icon assets.
- `docs/`: Documentation and DE test matrix.

## Development

```bash
cargo run -p clipd -- --version
cargo test -p clipd-core
```

System build dependencies (Debian/Ubuntu):

```bash
sudo apt install libgtk-4-dev pkg-config
```

## License

`GPL-3.0-or-later` — see [LICENSE](./LICENSE).
