---
phase: 7
title: "Data-control backend"
status: in-review
priority: P1
effort: "7d"
dependencies: [5]
---

# Phase 7: Data-control backend
<!-- Updated: Validation Session 1 - license/app id/GNOME 42+/KDE paste -->
<!-- Updated: Red Team Session 1 - calloop thread, self-echo bằng source đang sở hữu, đọc pipe ngoài dispatch có giới hạn/timeout, ack set bằng roundtrip, portal Registry.Register + token 0600, tiêu chí KDE thực tế -->

## Overview
Backend Wayland cho KDE Plasma, Hyprland, Sway, COSMIC: `ext-data-control-v1` (fallback `zwlr-data-control-v1` cho wlroots cũ / Plasma < 6.5) để watch/set; dán qua `zwp_virtual_keyboard_v1` (wlroots) hoặc portal RemoteDesktop (KDE).

## Requirements
- Functional:
  - Watch CLIPBOARD (bỏ primary). **Self-echo:** cờ `own_active` bật khi `set_selection` bằng source của clipd, tắt khi source nhận `cancelled`; event selection trong lúc `own_active` → bỏ qua, không đọc.
  - Đọc mime ưu tiên UTF-8 text > PNG (D5) qua pipe trên **worker riêng** (không trên dispatch thread), giới hạn kích thước phase 2 + timeout 2s.
  - Set: source + offer mimes, phục vụ `send(mime, fd)` trên worker; `wl_display.roundtrip()` xong mới ack `set`.
  - Paste:
    - wlroots: virtual keyboard trên **cùng connection** với data-control (keymap XKB qua memfd) → thứ tự set/phím đảm bảo.
    - KDE: portal RemoteDesktop qua `ashpd`; gọi `org.freedesktop.host.portal.Registry.Register("io.github.duknd.Clipd")` trước nếu xdg-desktop-portal ≥ 1.19.4; `persist_mode` persistent, token ở `$XDG_DATA_HOME/clipd/portal-token` (0600). Đã biết bug KDE 480235/480435 → hỏi lại quyền là chấp nhận được; từ chối/lỗi → fallback copy + notification.
    - Spike 0.5d: KWin `org_kde_kwin_fake_input` (cấp qua `X-KDE-Wayland-Interfaces` trong .desktop) — ổn định & không hỏi quyền → đường chính trên KDE, portal làm fallback.
  - `capture_target`: wlroots → `zwlr_foreign_toplevel_management_v1` (handle + app_id của toplevel activated); KDE → app None (paste key cấu hình tay), `paste` không kiểm được target → chỉ gửi phím khi popup đã mất focus.
- Non-functional: calloop (fd Wayland + channel lệnh), CPU idle ≈ 0.

## Architecture
- Crates: `wayland-client`, `wayland-protocols` (feature `staging` → `ext::data_control`, đã xác minh), `wayland-protocols-wlr`, `wayland-protocols-misc`, `xkbcommon`, `calloop` + `calloop-wayland-source`, `ashpd` (portal, chạy trên glib executor).
- Detect: registry globals có `ext_data_control_manager_v1` (ưu tiên) hoặc `zwlr_data_control_manager_v1` → backend này; không có (GNOME) → gnome backend.
- Tham khảo: `wl-clipboard-rs`, `cliphist`.

## Related Code Files
- Create: `crates/clipd/src/backend/datactl/{mod.rs,watch.rs,source.rs,pipe_io.rs,vkbd.rs,portal_paste.rs,toplevel.rs}`, `crates/clipd/protocols/` (XML vendored nếu cần)
- Modify: `crates/clipd/src/backend/detect.rs`

## Implementation Steps
1. Registry probe + abstraction mỏng ext/wlr.
2. `watch.rs` + `pipe_io.rs` (worker, giới hạn, timeout) + self-echo.
3. `source.rs`: set + roundtrip ack, giữ source tới `cancelled`.
4. `vkbd.rs`; `toplevel.rs`.
5. `portal_paste.rs` (Registry.Register, token 0600) + spike fake-input.
6. Test nested Sway/Hyprland trên GNOME; KDE Plasma 6 trong VM. Điền hàng **Sway**, **Hyprland**, **KDE 6 Wayland** vào ma trận.

## Success Criteria (Definition of Done = 3 hàng trong ma trận pass)
- [ ] Sway + Hyprland: watch/set/dán text + ảnh; terminal (foot/kitty) tự Ctrl+Shift+V; đổi focus giữa chừng → không dán
- [ ] KDE Plasma 6.0–6.4 (wlr) và 6.5+ (ext): watch/set OK; dán qua portal (hoặc fake-input) sau khi cấp quyền; nếu bị hỏi lại sau reboot → fallback notification hoạt động
- [ ] Nguồn clipboard treo → timeout, backend vẫn chạy
- [ ] Kết luận spike fake-input ghi vào phase file

## Risk Assessment
- Spike KWin fake-input: hoãn, cần VM KDE Plasma 6. Đường chính hiện tại là portal RemoteDesktop + fallback notification.
- KWin 6.5+ chỉ còn `ext_data_control_manager_v1` (đã xác minh) → ext là đường chính bắt buộc.
- Klipper chiếm Meta+V mặc định trên KDE → docs tắt Klipper/đổi phím.
- Portal RemoteDesktop thường không có trên Sway/Hyprland → dùng virtual keyboard ở đó.
