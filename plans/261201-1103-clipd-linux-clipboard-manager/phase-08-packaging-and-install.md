---
phase: 8
title: "Packaging and install"
status: in-review
priority: P2
effort: "4d"
dependencies: [6, 7]
---

# Phase 8: Packaging and install
<!-- Updated: Validation Session 1 - license/app id/GNOME 42+/KDE paste -->
<!-- Updated: Red Team Session 1 - 2 UUID system-wide, --setup/--unsetup lưu và trả lại phím tắt, D-Bus service file, đóng kèm gtk4-layer-shell, kiểm tra thứ tự link -->

## Overview
Đóng gói .deb, .rpm, AUR, tarball + install.sh; autostart; D-Bus activation; extension 2 UUID system-wide; hướng dẫn hotkey từng DE.

## Requirements
- Functional:
  - Cài: `/usr/bin/clipd`; `/usr/share/applications/io.github.duknd.Clipd.desktop`; `/usr/share/dbus-1/services/io.github.duknd.Clipd.service` (`Exec=/usr/bin/clipd --daemon`) để `clipd --toggle` / action luôn tới được daemon; `/etc/xdg/autostart/clipd-autostart.desktop` (`Exec=clipd --daemon`); icon; extension: `/usr/share/gnome-shell/extensions/{clipd-legacy@duknd.github.io,clipd@duknd.github.io}/` + gschema đã compile. GNOME tự chỉ nạp bản hợp `shell-version` → không copy vào home, gỡ package xoá sạch file extension.
  - `clipd --setup` (daemon tự chạy lần đầu, idempotent, marker `~/.config/clipd/setup-done`): thêm 2 UUID vào `org.gnome.shell enabled-extensions`; lưu giá trị cũ `toggle-message-tray` vào `~/.config/clipd/saved-keybindings.toml` rồi bỏ `<Super>v`; notification "Đăng xuất một lần để kích hoạt". DE khác → in hướng dẫn hotkey.
  - `clipd --unsetup`: gỡ 2 UUID khỏi danh sách enabled, trả lại phím tắt đã lưu, xoá marker. Docs gỡ cài đặt: chạy `clipd --unsetup` trước khi remove (package script chạy bằng root, không sửa được home của từng user); extension tự tắt hotkey khi không còn binary nên phần sót lại vô hại.
  - Gỡ cài đặt không xoá dữ liệu user trừ khi purge.
- Non-functional: build reproducible trong CI, artifact gắn GitHub Release; `LICENSE` (GPL-3.0-or-later) trong mọi package.

## Architecture
- **Quyết định D4 (`gtk4-layer-shell`):** Dùng gói có sẵn của distro (không tự build `.so` + rpath):
  - `jammy` `.deb` (Ubuntu 22.04/24.04): không có layer-shell, build trên `ubuntu-22.04`.
  - `layershell` `.deb` (Ubuntu/Kubuntu 26.04+): build trong container `ubuntu:26.04` với `--features layer-shell` (`[package.metadata.deb.variants.layershell]`, `Depends: $auto, libgtk-4-1, libgtk4-layer-shell0`).
  - `.rpm`: build trong container `fedora:latest` (`gtk4-devel`, `gtk4-layer-shell-devel`, `--features layer-shell`).
  - AUR: `depends=(gtk4 gtk4-layer-shell xdg-desktop-portal)`, `--features layer-shell`.
  - Tarball: build portable không có layer-shell.
- CI kiểm tra thứ tự link thật trong `readelf -d target/release/clipd`: dòng `libgtk4-layer-shell` phải đứng trước `libgtk-4.so` (và `libwayland-client` nếu có mặt); `crates/clipd/build.rs` gắn link-arg sớm khi bật feature `layer-shell`.
- AUR: `packaging/aur/PKGBUILD` (build from source tag).
- Tarball: binary build trên 24.04 + data + extension + `install.sh`/`uninstall.sh` (prefix `~/.local` hoặc `/usr/local`; `uninstall.sh` gọi `clipd --unsetup`).
- Runtime deps: gtk4, xdg-desktop-portal (+ gtk4-layer-shell trên distro có sẵn).
- Docs `docs/hotkeys.md`: GNOME (tự động), KDE (System Settings → Shortcuts → lệnh `clipd --toggle`, tắt Klipper), Hyprland (`bind = SUPER, V, exec, clipd --toggle` + `windowrulev2 = float, class:^(io.github.duknd.Clipd)$`), Sway (`bindsym $mod+v exec clipd --toggle` + `for_window [app_id="io.github.duknd.Clipd"] floating enable`), X11 DE khác.

## Related Code Files
- Create: `packaging/{deb,rpm,aur,tarball}/*`, `data/{io.github.duknd.Clipd.desktop,io.github.duknd.Clipd.service,clipd-autostart.desktop,icons/}`, `docs/{hotkeys.md,install.md,uninstall.md}`, `.github/workflows/release.yml`, `crates/clipd/src/setup.rs`
- Modify: `crates/clipd/Cargo.toml` (`[package.metadata.deb]`, `[package.metadata.generate-rpm]`), `crates/clipd/src/cli.rs` (`--setup`, `--unsetup`)

## Implementation Steps
1. Desktop/service/autostart + icon.
2. `setup.rs`: setup/unsetup idempotent + test với gsettings backend memory (`GSETTINGS_BACKEND=memory`).
3. Spike gtk4-layer-shell vs GTK 4.6 → chọn 1 hay 2 .deb; CI build + kiểm tra link.
4. cargo-deb + cargo-generate-rpm; PKGBUILD (container Arch); tarball.
5. Release workflow khi push tag `v*`.

## Success Criteria
- [ ] VM sạch từng định dạng → login → daemon chạy; GNOME: sau 1 lần đăng xuất Super+V hoạt động; DE khác theo docs
- [ ] .deb trên **Kubuntu** (Plasma 6): popup có focus, nổi giữa màn hình
- [ ] `clipd --unsetup` + remove → không còn autostart/extension, `<Super>v` của message tray được trả lại
- [x] Daemon bị kill → Super+V vẫn mở được popup (D-Bus activation / launch) *(D-Bus activation qua `.service` và `clipd --toggle` khi daemon đã chết đều mở lại được, lịch sử giữ nguyên)*

## Risk Assessment
- Bản đóng kèm gtk4-layer-shell phải được cập nhật bảo mật theo bản upstream → theo dõi release.
- `enabled-extensions` chứa UUID không hợp phiên bản → GNOME bỏ qua (vô hại).
