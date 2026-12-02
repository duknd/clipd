---
title: "clipd - Linux clipboard history manager (MVP)"
description: "Rust + GTK4 clipboard history (Win+V style) cho GNOME/KDE/Hyprland/Sway/X11: popup hotkey, tự dán, ảnh, pin + search, TTL"
status: in-review
priority: P2
branch: "main"
tags: [rust, gtk4, wayland, x11, gnome-extension, clipboard]
blockedBy: []
blocks: []
created: "2026-12-01T04:15:04.522Z"
createdBy: "ck:plan"
source: skill
---

# clipd - Linux clipboard history manager (MVP)

## Overview
App ở repo `~/my_project/clipd`. Nhẹ (daemon rảnh RSS ≤ 15 MB), mượt (phím → frame đầu ≤ 100ms), chạy mọi DE.
Brainstorm: [brainstorm-261201-1103-clipd-linux-clipboard-manager-report.md](../reports/brainstorm-261201-1103-clipd-linux-clipboard-manager-report.md)

**Quyết định đã chốt:** GPL-3.0-or-later; app ID `io.github.duknd.Clipd`; GNOME 42+; Rust + GTK4 native; 3 backend (X11 / Wayland data-control / GNOME extension bridge); 1 DB `~/.local/share/clipd/clipd.db`, lịch sử giữ qua reboot, dọn bằng TTL (default 24h: off/1h/12h/24h/7d) + "Xoá tất cả"; pin vĩnh viễn; không lọc dữ liệu nhạy cảm; đóng gói deb/rpm/AUR/tarball; MVP hỗ trợ đủ DE.
- **D1:** `config.toml` sai định dạng → dùng cấu hình mặc định, thông báo lỗi, **không ghi đè** file của người dùng.
- **D2:** Không lọc dữ liệu nhạy cảm.
- **D3:** Phím `Delete` chỉ xoá item khi ô tìm kiếm trống; `Shift+Delete` luôn xoá item.
- **D4 [đổi spec]:** Đóng gói `.deb` tách 2 biến thể: `jammy` (Ubuntu 22.04/24.04, không `layer-shell`) và `layershell` (Ubuntu 26.04+, có `libgtk4-layer-shell0` đứng trước `libgtk-4` trong `DT_NEEDED`).
- **D5 [đổi spec]:** Khi clipboard có cả text và ảnh, ưu tiên đọc text (`UTF8_STRING` / `text/plain;charset=utf-8` > `image/png`).
- **D6:** Extension GNOME dùng chung 2 UUID system-wide (`clipd-legacy@duknd.github.io` 42–44, `clipd@duknd.github.io` 45–51).
- **D7 [đổi spec]:** Tách 2 tiến trình `clipd` (daemon `gio::Application`, không link GTK4) và `clipd-popup` (GTK4 UI bật khi cần, thoát ngay khi ẩn, mặc định `GSK_RENDERER=cairo` nếu chưa đặt).
- **D8 [thêm scope]:** Tray icon. GNOME: nút top bar trong extension clipd. KDE / Sway / Hyprland / X11: daemon export StatusNotifierItem + `com.canonical.dbusmenu` qua gio, không thêm thư viện; tự tắt khi extension GNOME đang chạy. Menu: Mở lịch sử · Xoá lịch sử (submenu xác nhận, giữ pin) · Thoát clipd. Click trái mở menu.

## Phases
| Phase | Name | Status |
|-------|------|--------|
| 1 | [Scaffold workspace](./phase-01-scaffold-workspace.md) | Done (verified Ubuntu 22.04 GTK4 build + clippy) |
| 2 | [Core store and settings](./phase-02-core-store-and-settings.md) | Done (19/19 tests + 50k release bench pass) |
| 3 | [X11 backend](./phase-03-x11-backend.md) | In review (`e2e-x11.sh` pass; interactive DE paste pending) |
| 4 | [GTK4 popup UI](./phase-04-gtk4-popup-ui.md) | In review (GTK 4.6 build pass; desktop UX pending) |
| 5 | [Select and paste flow](./phase-05-select-and-paste-flow.md) | In review (unit tests pass; desktop paste pending) |
| 6 | [GNOME extension and backend](./phase-06-gnome-extension-and-backend.md) | In review (code + unit tests; GNOME Shell VM pending) |
| 7 | [Data-control backend](./phase-07-data-control-backend.md) | In review (code + unit tests; Sway/Hyprland/KDE VM pending) |
| 8 | [Packaging and install](./phase-08-packaging-and-install.md) | In review (2 .deb jammy + layershell (26.04+) + rpm + AUR + tarball; VM test pending) |
| 9 | [Test matrix and perf validation](./phase-09-test-matrix-and-perf-validation.md) | In review (scripts + X11 E2E pass; full DE matrix pending) |
| 10 | [Low-memory daemon-popup split](./phase-10-low-memory-daemon-popup-split.md) | In review (D7: tách `clipd` + `clipd-popup`, async thumbnail, `measure-lowmem.sh`) |

Thứ tự (1 người làm, tuần tự): 1 → 2 → 3 → 4 → 5 → 6 → 7 → 8 → 9. Mỗi phase backend (3, 6, 7) và phase 8 chỉ xong khi các hàng tương ứng trong `docs/test-matrix.md` pass. Ước lượng **36 ngày công + buffer ≈ 40 ngày** (khoảng 38–45), đã tính học Rust/GTK.

## Acceptance criteria (MVP)
- 6 môi trường chính (GNOME 42 Wayland/X11, GNOME 46+/51, KDE 6 Wayland, Hyprland, Sway) + .deb trên Kubuntu: copy text/ảnh vào history; Super+V → chọn → dán đúng cửa sổ đích (terminal tự Ctrl+Shift+V nơi xác định được app; KDE dùng paste key cấu hình); không chắc chắn → chỉ copy + thông báo.
- Pin + search không dấu/substring; TTL đúng; reboot giữ history + pin; clear all giữ pin.
- Bảo mật: chỉ clipd gọi được API extension; file 0600; xoá là xoá thật.
- Daemon rảnh RSS ≤ 15 MB (1k và 50k item), khi popup đóng RAM quay về mức daemon, CPU ≈ 0, phím → frame đầu ≤ 100ms, search 10k < 20ms, chọn → dán < 150ms.
- Cài được qua .deb/.rpm/AUR/tarball, autostart sau login; `clipd --unsetup` trả lại trạng thái cũ.

## Key risks
API Mutter đổi mỗi bản (GNOME 51 đã bỏ `Clutter.get_default_backend`) · 2 UUID extension · activation token/focus trên GNOME · X11 INCR ảnh lớn · KDE auto-paste qua portal (có thể hỏi lại quyền sau reboot) · KWin 6.5+ chỉ ext-data-control · gtk4-layer-shell vs GTK 4.6 trên .deb · test 9 môi trường tốn thời gian.

## Dependencies
Không phụ thuộc plan khác (plan `261201-1100-trust-reach-agent-roadmap` thuộc AnyDB, không chồng lấn).

## Unresolved questions
- Kết quả spike KWin fake-input (phase 7) — hoãn, cần VM KDE (phase 7 đã ghi).

## Validation Log

### Session 1 — 2026-12-01
**Verification Results**
- Claims checked: 6 (external facts; repo chưa tồn tại nên không có claim file/symbol)
- Verified: 4 | Failed: 1 (đã sửa) | Unverified: 1 (chấp nhận rủi ro)
- Tier: Full (9 phases), giới hạn ở claim ngoài
- ✅ wayland-protocols có `ext::data_control` (feature staging) · ✅ libsqlite3-sys bundled bật FTS5 · ✅ Ubuntu 22.04 GTK 4.6.9, không có gtk4-layer-shell (có từ 24.10) · ✅ Mutter không có data-control (mutter#524/#1602)
- ❌→sửa: "KWin hỗ trợ ext + wlr" — Plasma 6.5+ bỏ wlr, chỉ còn ext-data-control (phase 7 cập nhật)
- ⚠️ Portal RemoteDesktop KDE có thể không giữ quyền qua reboot (bugs.kde.org 480235, 480435)

**Decisions (4 câu hỏi)**
1. License → **GPL-3.0-or-later** (phase 1, 8)
2. App ID → **`io.github.duknd.Clipd`** (GitHub `duknd`; user đổi từ `duk-dev` giữa phiên red-team, không còn cần đổi `-`→`_`); extension UUID `clipd@duknd.github.io` (phase 1, 6, 8)
3. GNOME tối thiểu → **42+**, giữ 2 biến thể extension; 1 package ship cả 2 (~~`clipd --setup` chọn bản đúng~~ → red-team #5: 2 UUID system-wide, GNOME tự chọn) (phase 6, 8)
4. KDE auto-paste → **portal + fallback copy/notification**, spike 0.5d KWin fake-input (phase 7)

### Whole-Plan Consistency Sweep
- Đã đọc lại plan.md + 9 phase; grep placeholder `<owner>`, `<app-id>`, `io.github.clipd`, license "open question", "Plasma 5.27", "22.04 thiếu" → 0 chỗ còn sót.
- uinput đã loại khỏi plan (fallback = copy + notification), không còn tham chiếu trong phase files.
- Unresolved contradictions: ~~0~~ — **sai**: phase 6 vs phase 8 mô tả 2 cách cài extension khác nhau; red-team phát hiện và đã sửa (2 UUID system-wide).

## Red Team Review

### Session — 2026-12-01
**Findings:** 15 (15 accepted, 1 sub-proposal rejected) — gộp từ 32 phát hiện của 4 reviewer
**Severity breakdown:** 4 Critical, 10 High, 1 Medium

| # | Finding | Severity | Disposition | Applied To |
|---|---------|----------|-------------|------------|
| 1 | Extension D-Bus không xác thực (đọc clipboard + gõ phím từ process bất kỳ) | Critical | Accept | Phase 6 |
| 2 | Hotkey→focus GNOME hỏng (không MetaWindow, không activation token, daemon chết) | Critical | Accept | Phase 4, 6, 8 |
| 3 | Ước lượng 23.5d phi thực tế, test dồn cuối | Critical | Accept | plan, Phase 3, 6, 7, 9 |
| 4 | GNOME 51 bỏ `Clutter.get_default_backend`; vòng đời extension | Critical | Accept | Phase 6 |
| 5 | Cài extension mâu thuẫn, gỡ không sạch, mất phím tắt message tray | High | Accept | Phase 6, 8 |
| 6 | Việc nặng trên main thread | High | Accept | Phase 2, 3, 4 |
| 7 | Ảnh/RAM vượt mục tiêu 40MB | High | Accept | Phase 2, 4, 9 |
| 8 | Interface backend sync vs async; thứ tự set/phím | High | Accept | Phase 3, 5, 7 |
| 9 | Self-echo bằng hash → đọc lại, deadlock | High | Accept | Phase 3, 5, 6, 7 |
| 10 | Dán không kiểm cửa sổ đích, timeout vẫn dán | High | Accept | Phase 5, 6 |
| 11 | Tên terminal X11 vs app id Wayland; tiêu chí KDE bất khả | High | Accept | Phase 5, 7, 9 |
| 12 | .deb thiếu layer-shell hỏng KDE/wlroots; CI runner mâu thuẫn | High | Accept | Phase 1, 4, 8, 9 |
| 13 | Input không giới hạn/timeout; D-Bus 128MB sai (mảng 64 MiB) | High | Accept | Phase 2, 3, 6, 7 |
| 14 | Quyền file 0644, xoá không thật; token portal KDE dùng chung | High | Accept | Phase 2, 4, 7 |
| 15 | Search không dấu sai với "đ"; tokenizer ngoài schema v1 | Medium | Accept | Phase 2 |
| — | Kiểm `/proc/pid/exe` của daemon chống chiếm tên trước | — | Reject | Same-user process đã đọc được `clipd.db` → không thêm ranh giới bảo vệ; giữ check sender phía extension |

Reports: `reports/from-code-reviewer-to-planner-red-team-{assumption-destroyer,failure-mode-analyst,scope-complexity-critic}-plan-review-report.md` (Security Adversary trả kết quả inline).

### Whole-Plan Consistency Sweep
- Decision delta: 2 UUID system-wide (bỏ copy vào home); action `app.toggle` + launch context (bỏ `App.Toggle`/`dbus_service.rs`); self-echo theo owner (bỏ `last_set_hash`); backend async có ack; dán chỉ khi focus khớp target; giới hạn mỗi mục; trigram + cột folded; writer/reader thread; CI ubuntu-22.04; ước lượng ~40d; latency đầu-cuối < 100ms.
- Đã đọc lại plan.md + 9 phase; grep `last_set_hash`, `App.Toggle`, `dbus_service`, `128MB`, `ubuntu-latest`, `remove_diacritics`, `~/.local/share/gnome-shell`, `(3 ∥ 4)`, `23.5` → chỉ còn trong bảng log red-team (cố ý).
- Validation log mục 3 đã đánh dấu superseded.
- Unresolved contradictions: **0**.
- Còn mở (không phải mâu thuẫn): GTK tối thiểu của gtk4-layer-shell (quyết định 1 hay 2 .deb, phase 8); layer-shell window có phát `is-active` không (phase 4); app id GNOME Terminal trên GNOME 42 Wayland (đã liệt kê cả 2 tên); kết quả spike KWin fake-input (phase 7).
