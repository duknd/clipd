---
phase: 4
title: "GTK4 popup UI"
status: in-review
priority: P1
effort: "4d"
dependencies: [2]
---

# Phase 4: GTK4 popup UI
<!-- Updated: Validation Session 1 - license/app id/GNOME 42+/KDE paste -->
<!-- Updated: Red Team Session 1 - action toggle của GApplication + activation token, đo từ lúc nhấn phím, model metadata + phân trang + LRU thumbnail, umask + purge lúc khởi động -->

## Overview
GtkApplication single-instance, daemon mode, popup lịch sử/pin với search, thumbnail, điều khiển bàn phím. Popup dựng sẵn & ẩn để hiện nhanh.

## Requirements
- Functional:
  - `clipd --daemon`: `umask(0o077)`, purge TTL ngay, chạy nền (`app.hold()`), không hiện cửa sổ.
  - `clipd --toggle`: kích hoạt **GApplication action `app.toggle`** trên instance chính (qua `org.gtk.Actions`), kèm **activation token** trong platform-data (lấy từ `XDG_ACTIVATION_TOKEN`/`DESKTOP_STARTUP_ID` do launcher đặt); chưa có instance → khởi động rồi hiện popup. Không có interface D-Bus tự viết.
  - `clipd --quit`, `clipd --clear`, `clipd --setup`, `clipd --unsetup` (phase 8).
  - Mở popup: gọi `backend.capture_target()` **trước** khi present, lưu target cho phase 5.
  - Popup: search entry focus sẵn, 2 tab Lịch sử / Đã pin, row = preview 2 dòng hoặc thumbnail + thời gian tương đối, icon pin.
  - Phím: ↑↓, Enter (phase 5), Shift+Enter (chỉ copy), Ctrl+P pin/unpin, Delete (chỉ xoá khi ô search trống, Shift+Delete luôn xoá — D3), Esc/mất focus → ẩn/thoát (D7), Ctrl+Tab đổi tab.
  - Config sai định dạng → dùng mặc định, không ghi đè `config.toml` (D1).
  - Popover settings: TTL, paste key, "Xoá tất cả" (confirm).
- Non-functional:
  - Instance chính: action → frame đầu < 50ms; **đầu-cuối từ lúc nhấn phím < 100ms** (gồm spawn process `--toggle`).
  - RAM: model chỉ giữ metadata (id, kind, preview, thumb_path, pinned, time); phân trang 200 item, nạp thêm khi cuộn; cache thumbnail LRU 64 texture.

## Architecture
- `gtk::Application` flags `HANDLES_COMMAND_LINE`; action `toggle` đăng ký trong `startup`. Remote instance: nếu đo thấy chậm, xử lý `--toggle` **trước GTK init** bằng `gio::DBusConnection` gọi `org.gtk.Actions.Activate("toggle", [], {activation-token})`.
- Present với token: dùng token từ platform-data (`gtk::Window::set_startup_id`); xác minh GTK 4.6 xử lý đúng trên Mutter/KWin.
- Model: `gio::ListStore<ClipObject>` (GObject bọc metadata); search debounce 50ms → `StoreReader` (LIMIT 200) → splice.
- Window: undecorated ~420×520; KDE/wlroots dùng layer-shell khi build có (layer OVERLAY, keyboard EXCLUSIVE, giữa màn hình); không có layer-shell → window thường + activation token (Sway/Hyprland: docs float rule `app_id=io.github.duknd.Clipd`). GNOME/X11 window thường, X11 đặt gần con trỏ.
- Thumbnail: load async `gdk::Texture::from_filename(thumb_path)` trên worker → LRU.
- TTL timer: `glib::timeout_add_seconds_local(600)` gửi lệnh purge sang `StoreWriter` (không xoá trên main thread).
- CSS quy ước `c-*` trong `data/style.css` (`gtk::CssProvider`), theo theme sáng/tối.

## Related Code Files
- Create: `crates/clipd/src/{app.rs,cli.rs,toggle_remote.rs}`, `crates/clipd/src/ui/{popup.rs,row.rs,clip_object.rs,list_model.rs,thumb_cache.rs,settings_popover.rs,layer.rs}`, `data/style.css`

## Implementation Steps
1. `cli.rs` + `app.rs`: Application, action `toggle`, command-line routing, umask, purge khởi động.
2. `toggle_remote.rs`: đường nhanh `org.gtk.Actions.Activate` kèm token (chỉ bật nếu đo vượt ngân sách).
3. `clip_object.rs`, `list_model.rs` (phân trang), `thumb_cache.rs` (LRU), `row.rs`.
4. `popup.rs`: layout + key controller + capture target khi mở + ẩn khi `is-active` = false.
5. `layer.rs` (feature `layer-shell`, `gtk4_layer_shell::is_supported()`).
6. `settings_popover.rs`.
7. Nối backend event → ingest worker → StoreWriter → prepend model nếu popup mở.

## Success Criteria
- [x] `clipd --toggle` 20 lần: bật/tắt không lag, chỉ 1 instance chính *(Xvfb, `.deb` cài trên Ubuntu 22.04 sạch: 20/20 đúng, 1 daemon, 0 zombie)*
- [ ] Đo từ keypress (timestamp của extension trên GNOME / wrapper `date +%s%N` ở DE khác) → frame đầu < 100ms; trong instance chính < 50ms *(Xvfb, `.deb` cài sạch: 71–79 ms; chờ đo trên máy thật)*
- [ ] Popup có focus ngay trên GNOME X11 (Wayland kiểm ở phase 6), Sway, Hyprland, KDE
- [ ] 50k item: mở popup + cuộn + search mượt, RSS không tăng theo số item
- [ ] Toàn bộ thao tác làm được chỉ bằng bàn phím

## Risk Assessment
- Activation token có thể không được GTK 4.6 dùng tự động → set thủ công `set_startup_id`; GNOME Wayland xử lý ở phase 6 (extension launch với launch context).
- Chưa xác minh: layer-shell window có phát `is-active` đúng không → kiểm sớm, nếu không dùng `EventControllerFocus` trên search entry.
