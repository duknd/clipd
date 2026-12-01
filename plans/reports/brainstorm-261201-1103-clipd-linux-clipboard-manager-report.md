# Brainstorm: clipd — Clipboard history manager cho Linux

- Date: 2026-12-01 · Status: approved · Modes: none
- Repo đích: `~/my_project/clipd` (repo riêng, KHÔNG thuộc AnyDB)

## 1. Problem & requirements
- Vấn đề: Linux thiếu clipboard history kiểu Windows (Win+V) vừa **nhẹ + mượt** vừa chạy **mọi DE**. Tool hiện có (Clipboard Indicator, Pano) là GNOME-only, Pano phụ thuộc libgda dễ hỏng.
- Đối tượng: phát hành công khai, nhiều distro/DE.
- MVP bắt buộc: phím tắt mở popup, tự dán khi chọn, lưu ảnh, pin + tìm kiếm.
- Môi trường: GNOME Wayland, GNOME X11, KDE Wayland, Hyprland, Sway (COSMIC qua data-control nếu có).
- Lưu trữ: không giới hạn số mục; lịch sử GIỮ qua reboot; dọn bằng TTL (default 24h, user chỉnh: off/1h/12h/24h/7d) + nút "Xoá tất cả"; pin không bao giờ tự xoá.
- Không lọc dữ liệu nhạy cảm (user decision).
- Đóng gói: .deb, .rpm, AUR (PKGBUILD), tarball + install.sh.

## 2. Ràng buộc kỹ thuật (đã xác minh)
- GNOME/Mutter KHÔNG hỗ trợ `wlr/ext-data-control` → app nền không đọc được clipboard; bắt buộc GNOME Shell extension làm cầu nối.
- Wayland chặn giả lập phím & global hotkey cho app thường.
- Wails/Tauri trên Linux = WebKitGTK (~120-200MB RAM) → loại vì trái tiêu chí "nhẹ".
- Flatpak không hợp: sandbox chặn clipboard nền, giả lập phím, cài extension.

## 3. Approaches đã đánh giá
| Hướng | Ưu | Nhược | Kết luận |
|---|---|---|---|
| Rust + GTK4 native + GNOME extension bridge | ~20-40MB RAM, popup tức thì, native | Học Rust/GTK; maintain extension | **Chọn** |
| Go + Wails | Stack quen, MVP nhanh | Nặng (WebKitGTK), lib Wayland Go non | Loại |
| GNOME extension thuần (GJS) | Nhẹ nhất trên GNOME | GNOME-only, đụng Clipboard Indicator | Loại |

## 4. Giải pháp chốt
### Kiến trúc (Cargo workspace, 1 binary `clipd`)
- `core`: ClipItem (id, kind text/image, mime, sha256, preview, created_at, last_used_at, pinned), Store SQLite (rusqlite) + FTS5, dedup theo hash (trùng → bump lên đầu), TTL cleaner (mỗi 10 phút, bỏ qua pinned).
- `backends`: trait `ClipboardBackend { watch(), set(item), paste() }`
  - `x11`: x11rb — XFixes watch, XTest paste.
  - `datactl`: ext-data-control-v1, fallback zwlr-data-control-v1 (KDE/Hyprland/Sway/COSMIC); paste: virtual-keyboard (wlroots) / portal RemoteDesktop (KDE, lưu restore token); fallback cuối uinput (cần udev rule).
  - `gnome`: D-Bus ↔ extension (signal ClipboardChanged; methods SetContent, Paste qua Clutter virtual device).
  - Auto-detect: XDG_SESSION_TYPE → XDG_CURRENT_DESKTOP → probe Wayland globals.
- `ui`: GTK4, `GtkListView` (virtualized), ô search focus sẵn, tab Lịch sử/Đã pin, thumbnail ảnh; `gtk4-layer-shell` trên KDE/wlroots. Window dựng sẵn & ẩn → show tức thì.
- `extension/`: GJS ~150-200 dòng, 2 biến thể: legacy (GNOME 42-44) + ESM (45+).
- Hotkey: `clipd --toggle` (GtkApplication single-instance → instance 2 gửi activate cho instance chạy sẵn, không cần IPC riêng). install script tự gán Super+V trên GNOME (gỡ binding Super+V mặc định của message tray); DE khác: docs.

### Luồng dán
select → set clipboard → hide popup → chờ focus trả về (~60ms) → inject Ctrl+V (phím dán chỉnh được trong settings, terminal cần Ctrl+Shift+V).

### Phím trong popup
↑↓ chọn · Enter dán · Ctrl+P pin/unpin · Del xoá · Esc đóng · gõ = search.

### Lưu trữ
| Dữ liệu | Vị trí |
|---|---|
| DB (history + pinned flag) | `~/.local/share/clipd/clipd.db` |
| Ảnh + thumbnail | `~/.local/share/clipd/img/<sha256>.png` |
| Settings | `~/.config/clipd/config.toml` (ttl, paste_key, theme) |

## 5. Success metrics / acceptance
- Idle RAM < 40MB, idle CPU ≈ 0%.
- Hotkey → popup hiển thị < 50ms; search 10k mục < 20ms.
- 5 môi trường: copy text/ảnh từ mọi app đều vào history; Super+V → chọn → dán đúng vào gedit, Firefox, Chrome, VS Code, terminal (với paste key phù hợp).
- Reboot: history + pin còn nguyên; TTL dọn đúng mục chưa pin; "Xoá tất cả" giữ pin.
- Cài được qua .deb/.rpm/AUR/tarball; autostart qua `/etc/xdg/autostart/clipd.desktop`.

## 6. Out of scope (MVP)
Sync nhiều máy, snippet/template, lọc dữ liệu nhạy cảm, preview HTML/rich text, portal GlobalShortcuts, Flatpak.

## 7. Risks
1. GNOME extension: 2 biến thể (42-44 vs 45+ ESM), dễ vỡ mỗi bản GNOME mới.
2. KDE auto-paste: portal RemoteDesktop hỏi quyền lần đầu; fallback uinput cần udev rule (tác động bảo mật).
3. Test 5 môi trường: cần VM/nested compositor (Sway/Hyprland/KWin nested) — tốn thời gian nhất; MVP ước lâu hơn ~1.5-2x so với chỉ GNOME+X11 (user chấp nhận).
4. Rust/GTK4 learning curve (callback/clone — dùng `glib::clone!`).
5. Đọc ảnh trong extension phải dùng `Meta.Selection.transfer_async` theo mime (St.Clipboard chỉ text).

## 8. Next steps
1. `/ck:plan` (default mode) từ report này.
2. Phase gợi ý: scaffold workspace → core store/TTL → backend X11 → UI popup → paste flow → GNOME extension + backend → datactl backend → packaging → test matrix 5 DE.

## Unresolved questions
- Hỗ trợ tối thiểu bản GNOME nào (42+?) — đề xuất 42+ vì máy dev là 42.
- License phát hành (MIT/GPL-3.0?) — GTK bindings không ép, extension GNOME thường GPL-2.0+.
- Có cần settings window GUI trong MVP hay chỉ popover nhỏ trong popup (TTL, paste key, xoá tất cả) — đề xuất popover.
