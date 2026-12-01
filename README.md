# clipd

Lightweight Linux clipboard history manager written in Rust + GTK4 (`Win+V` style).

## Features
- **Universal Linux support:**
  - **X11:** XFixes watcher + INCR transfers + `_NET_ACTIVE_WINDOW` + XTest auto-paste
  - **GNOME Wayland (42–51):** Authenticated GNOME Shell extension (`clipd-legacy` for 42–44, `clipd` ESM for 45+)
  - **wlroots / KDE Plasma 6 Wayland:** `ext-data-control-v1` (with `zwlr-data-control-v1` fallback), `zwp_virtual_keyboard_v1`, and KDE RemoteDesktop portal fallback
- **Fast & low memory:** SQLite WAL + FTS5 trigram accent-insensitive search (`đ` → `d`), lazy payload loading, 256px thumbnails, bounded 64-texture LRU cache.
- **Secure by default:** `0700` directories, `0600` database/config/images, `secure_delete=ON`, FTS5 `secure-delete`, authenticated D-Bus bridge.

## Building from Source
Requires `libgtk-4-dev`, `pkg-config`, and Rust (`cargo`):
```bash
cargo build --release --locked -p clipd
```

Headless core + non-GUI tests (without `libgtk-4-dev`):
```bash
cargo test -p clipd-core
cargo test -p clipd --no-default-features
```

## Documentation
- [Install Guide](docs/install.md)
- [Hotkeys & Compositor Config](docs/hotkeys.md)
- [Uninstall Guide](docs/uninstall.md)
- [Test Matrix](docs/test-matrix.md)

## License
`GPL-3.0-or-later` — see [LICENSE](LICENSE).
