---
phase: 5
title: "Select and paste flow"
status: in-review
priority: P1
effort: "3d"
dependencies: [3, 4]
---

# Phase 5: Select and paste flow
<!-- Updated: Validation Session 1 - license/app id/GNOME 42+/KDE paste -->
<!-- Updated: Red Team Session 1 - dán chỉ khi focus khớp target, không dán khi timeout, set có ack trước khi gửi phím, so khớp terminal theo class/instance/app_id -->

## Overview
Chọn item → set clipboard (có ack) → ẩn popup → xác nhận focus về đúng cửa sổ đích → gửi phím dán. Mọi trường hợp không chắc chắn → chỉ copy + thông báo.

## Requirements
- Functional:
  - Enter/click: `load_full(id)` → `backend.set(content).await` (ack) → `StoreWriter.touch(id)` → hide → chờ focus về `target` (≤ 300ms) → `backend.paste(&target, key).await`.
  - **Không dán khi**: timeout chờ focus, focus ≠ target, `TargetMismatch`, `Unsupported`, lỗi → giữ nội dung trong clipboard + `gio::Notification` "Đã copy, nhấn Ctrl+V để dán".
  - Paste key: `target.app` khớp `terminal_apps` (so **class, instance, app_id**, không phân biệt hoa thường) → Ctrl+Shift+V; không biết app (KDE) hoặc không khớp → `config.paste_key`.
  - Shift+Enter: chỉ copy.
- Non-functional: chọn → dán < 150ms; không bao giờ dán vào popup hoặc cửa sổ khác target.

## Architecture
```rust
// target lấy khi mở popup (phase 4)
async fn select(item, target: Option<Target>) {
    let content = reader.load_full(item.id)?;
    backend.set(content).await?;                  // ack: đã own selection / roundtrip xong
    writer.send(Touch(item.id));
    popup.hide();
    let Some(t) = target else { return notify_copied() };
    if !wait_focus_on(&t, Duration::from_millis(300)).await { return notify_copied() }
    match backend.paste(&t, pick_key(&t.app, &config)).await {
        Ok(PasteOutcome::Done) => {}
        _ => notify_copied(),
    }
}
```
- GNOME: `paste` = extension `PasteInto(window_id, key)` (kích hoạt + gửi phím trong một bước, phase 6).
- Default `terminal_apps` (cả tên X11 lẫn Wayland app id): gnome-terminal-server, Gnome-terminal, org.gnome.Terminal, org.gnome.Console, kgx, konsole, org.kde.konsole, kitty, Alacritty, foot, footclient, org.wezfurlong.wezterm, wezterm, tilix, com.gexperts.Tilix, xterm, XTerm, ptyxis, org.gnome.Ptyxis.

## Related Code Files
- Create: `crates/clipd/src/paste_flow.rs`, `crates/clipd/src/notify.rs`, `crates/clipd/src/terminal_match.rs` (+ unit test)
- Modify: `crates/clipd/src/ui/popup.rs` (gọi select với target), `crates/clipd-core/src/config.rs` (default `terminal_apps`)

## Implementation Steps
1. `terminal_match.rs` + test (hoa/thường, class vs app_id).
2. `paste_flow.rs` (log timing từng bước), `wait_focus_on` theo backend.
3. `notify.rs` wrapper `gio::Notification`.
4. Test thủ công X11: gedit, Firefox, Chrome, VS Code, gnome-terminal, kitty.

## Success Criteria
- [ ] X11: dán đúng vào 6 app, terminal tự Ctrl+Shift+V
- [ ] Ảnh dán được vào LibreOffice/GIMP/Chrome
- [ ] Đổi focus sang cửa sổ khác trong lúc chờ → không dán, có notification
- [ ] Backend không hỗ trợ dán → notification, Ctrl+V tay ra đúng nội dung

## Risk Assessment
- Delay compositor khác nhau → `wait_focus_on` dựa trên sự kiện focus thật (không sleep cố định); timeout chỉ dẫn tới fallback an toàn.
