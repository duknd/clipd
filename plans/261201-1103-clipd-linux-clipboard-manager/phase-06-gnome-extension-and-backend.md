---
phase: 6
title: "GNOME extension and backend"
status: in-review
priority: P1
effort: "7d"
dependencies: [5]
---

# Phase 6: GNOME extension and backend
<!-- Updated: Validation Session 1 - license/app id/GNOME 42+/KDE paste -->
<!-- Updated: Red Team Session 1 - xác thực người gọi D-Bus, Paste enum + PasteInto, hotkey launch với launch context, bus_watch_name, dò API GNOME 51, 2 UUID system-wide, giới hạn transfer, self-echo bằng source -->

## Overview
GNOME Shell extension (GJS) làm cầu nối: theo dõi clipboard, set, dán vào cửa sổ đích, giữ hotkey. Backend `gnome` nói chuyện qua D-Bus. Hai UUID: `clipd-legacy@duknd.github.io` (GNOME 42–44, `imports.gi`) và `clipd@duknd.github.io` (45+, ESM).

## Requirements
- Functional:
  - Extension export bus `io.github.duknd.Clipd.Shell`, object `/io/github/duknd/Clipd/Shell`, interface `io.github.duknd.Clipd.Shell`:
    - signal `ClipboardChanged(as mimetypes)` (chỉ metadata)
    - `GetContent(s mime) → ay`, `SetContent(s mime, ay data)`, `PasteInto(t window_id, s key)`, `CaptureTarget() → (t window_id, s wm_class, s wm_class_instance, s gtk_app_id)`, `ProtocolVersion() → u`
  - **Xác thực:** extension theo dõi owner của `io.github.duknd.Clipd` (`Gio.bus_watch_name`); mọi method từ chối nếu `invocation.get_sender()` ≠ unique name của owner đó. `key` chỉ nhận `ctrl-v|ctrl-shift-v|shift-insert`. `PasteInto` chỉ hợp lệ trong 2s sau `SetContent` của cùng sender.
  - **Daemon xác minh extension:** owner của `.Shell` phải có PID (`GetConnectionUnixProcessID`) với `/proc/<pid>/comm` = `gnome-shell`; sai → không dùng.
  - **Hotkey:** extension giữ keybinding (gsettings schema của extension, default `<Super>v`) → chạy `clipd --toggle` qua `Gio.AppInfo.create_from_commandline(..., SUPPORTS_STARTUP_NOTIFICATION)` + `global.create_app_launch_context(timestamp, -1)` → activation token tới GTK `present()`; daemon chưa chạy thì được khởi động luôn. Không có `clipd` trong PATH → tắt keybinding.
  - **Vòng đời:** backend `gnome` watch tên `.Shell`: xuất hiện → (re)subscribe + kiểm `ProtocolVersion`; biến mất (khoá màn hình, restart shell, đăng nhập chưa xong) → **tạm dừng** (không fallback), sau 10s vẫn mất → notification hướng dẫn bật extension.
  - Đọc có giới hạn: `transfer_async` với size = giới hạn phase 2 (32 MiB ảnh / 10 MiB text), vượt → huỷ.
- Non-functional: mỗi file extension < 400 dòng; extension không lưu dữ liệu.

## Architecture
- Watch: `global.display.get_selection().connect('owner-changed', (sel, type, source) => ...)`; **bỏ qua nếu `source === this._ownSource`** (self-echo) → emit `ClipboardChanged(sel.get_mimetypes(type))`.
- Read: `transfer_async(CLIPBOARD, mime, limit, Gio.MemoryOutputStream, cancellable, cb)` → `steal_as_bytes()`.
- Set: `this._ownSource = Meta.SelectionSourceMemory.new(mime, GLib.Bytes)`; `set_owner(CLIPBOARD, this._ownSource)` rồi mới trả reply.
- PasteInto: tìm `Meta.Window` theo `get_id()` → `Main.activateWindow(w)` → chờ `focus-window` = w (≤ 300ms) → virtual keyboard `notify_keyval`; không khớp → lỗi `TargetMismatch`.
- Virtual keyboard, dò API: `const backend = global.stage?.context?.get_backend?.() ?? Clutter.get_default_backend();` → `get_default_seat().create_virtual_device(KEYBOARD_DEVICE)` (GNOME 51 đã bỏ `Clutter.get_default_backend`).
- Daemon: `gio::DBusProxy` gọi extension (không thêm zbus); toggle dùng action `app.toggle` của GApplication (phase 4), không có object D-Bus tự viết.
- Giới hạn D-Bus: mảng `ay` tối đa 64 MiB → đủ cho giới hạn 32 MiB.
- metadata.json: legacy `shell-version: ["42","43","44"]`; ESM `["45" … "51"]`; checklist mỗi bản GNOME mới: chạy test thủ công, thêm version, release.

## Related Code Files
- Create: `extension/clipd-legacy@duknd.github.io/{extension.js,metadata.json}`, `extension/clipd@duknd.github.io/{extension.js,metadata.json}`, `extension/schemas/org.gnome.shell.extensions.clipd.gschema.xml`, `extension/dbus-interface.xml`, `docs/gnome-version-checklist.md`
- Create: `crates/clipd/src/backend/gnome/{mod.rs,proxy.rs,verify.rs,lifecycle.rs}`
- Modify: `crates/clipd/src/backend/detect.rs` (GNOME Wayland → gnome; GNOME X11 → x11, hotkey vẫn qua extension nếu có)

## Implementation Steps
1. Bản legacy trước (máy dev GNOME 42), test nested `dbus-run-session -- gnome-shell --nested --wayland`.
2. Xác thực sender + enum key + `PasteInto` + self-echo.
3. Backend gnome: verify PID, lifecycle watch, đọc giới hạn.
4. Hotkey qua launch context; đo latency từ timestamp keybinding.
5. Bản ESM + dò API; test VM GNOME 46/47 và bản GNOME mới nhất (51).
6. Điền hàng **GNOME 42 Wayland**, **GNOME 46+ Wayland**, **GNOME 51** vào ma trận.

## Success Criteria (Definition of Done = 3 hàng GNOME trong ma trận pass)
- [ ] Copy text/ảnh từ app Wayland thuần (gnome-text-editor, Nautilus) và XWayland → vào lịch sử; clipd tự set → không ghi lại
- [ ] Super+V: popup có focus ngay; chọn → dán đúng cửa sổ đích (terminal tự Ctrl+Shift+V)
- [ ] `gdbus call` từ process lạ vào `GetContent`/`PasteInto` → bị từ chối
- [ ] Khoá/mở màn hình, restart shell (X11) → lịch sử tiếp tục ghi, không fallback sai
- [ ] GNOME 51: dán hoạt động (API mới)

## Risk Assessment
- Mutter đổi API mỗi bản → checklist + dò API; daemon cảnh báo khi `ProtocolVersion` lệch hoặc extension lỗi.
- Trên GNOME 45+, UUID legacy hiện "out of date" trong app Extensions (vô hại) → ghi chú trong docs.
- EGO có thể từ chối extension dạng bridge → phân phối kèm package (system-wide), EGO tuỳ chọn.
