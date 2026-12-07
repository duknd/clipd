# clipd

> **Status: Pre-alpha** — core storage/search/security tests pass; X11 E2E & GTK 4.6 build verified in Ubuntu 22.04 container. GNOME Wayland, KDE Plasma 6, Sway, and Hyprland E2E matrix rows are pending desktop/VM verification (see [docs/test-matrix.md](docs/test-matrix.md)).

Lightweight Linux clipboard history manager written in Rust + GTK4 (`Win+V` style).

## Features
- **X11 backend:** XFixes watcher, INCR transfers, `_NET_ACTIVE_WINDOW` + `WM_CLASS` capture, XTest auto-paste
- **GNOME Wayland backend (42–51):** Authenticated GNOME Shell extension (`clipd-legacy` for 42–44, `clipd` ESM for 45+)
- **Wayland data-control backend:** `ext-data-control-v1` (with `zwlr-data-control-v1` fallback), `zwlr_foreign_toplevel_management_v1`, `zwp_virtual_keyboard_v1`, and KDE RemoteDesktop portal fallback
- **Fast & low memory:** SQLite WAL + FTS5 trigram accent-insensitive search (`đ` → `d`), lazy payload loading, 256px thumbnails, bounded 64-texture LRU cache.
- **Tray icon:** top bar button from the clipd GNOME extension; StatusNotifierItem for KDE Plasma, waybar (Sway/Hyprland) and other SNI hosts. Menu: open history, clear history (pins kept), quit.
- **Secure by default:** `0700` directories, `0600` database/config/images, `secure_delete=ON`, FTS5 `secure-delete`, authenticated D-Bus bridge.

## Install
```bash
curl -fsSL https://raw.githubusercontent.com/duknd/clipd/master/scripts/install.sh | bash
```
The script picks the right package from the latest [release](https://github.com/duknd/clipd/releases) (.deb, .rpm or portable tarball), verifies its checksum, installs it and runs `clipd --setup`. See the [Install Guide](docs/install.md) for manual downloads.

## Uninstall
```bash
curl -fsSL https://raw.githubusercontent.com/duknd/clipd/master/scripts/install.sh | bash -s -- --uninstall
```
This restores your shortcuts and GNOME extension list (`clipd --unsetup`), then removes the package. Your history is kept; to delete it too, run `rm -rf ~/.local/share/clipd ~/.config/clipd`. See the [Uninstall Guide](docs/uninstall.md) for manual removal.

## Popup Keyboard Shortcuts
- `↑` / `↓`: Di chuyển chọn mục
- `Enter`: Copy và tự động dán vào cửa sổ trước đó
- `Shift+Enter`: Chỉ copy (không tự dán)
- `Ctrl+P`: Pin / bỏ pin mục đang chọn
- `Delete` (khi ô tìm kiếm trống) hoặc `Shift+Delete`: Xoá vĩnh viễn mục đang chọn
- `Ctrl+Tab`: Chuyển tab Lịch sử / Đã pin
- `Esc`: Ẩn popup (đang ở trang cài đặt thì quay về danh sách)

Mỗi dòng còn có nút copy (chỉ copy, không dán), nút pin và nút xoá, hiện khi rê chuột hoặc khi dòng đang được chọn. Nút ⚙ mở trang cài đặt (TTL, phím dán, xoá tất cả).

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
- [Releasing](docs/release.md)

## License
`GPL-3.0-or-later` — see [LICENSE](LICENSE).
