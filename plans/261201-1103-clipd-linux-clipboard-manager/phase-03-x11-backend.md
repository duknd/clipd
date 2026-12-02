---
phase: 3
title: "X11 backend"
status: in-review
priority: P1
effort: "4d"
dependencies: [2]
---

# Phase 3: X11 backend
<!-- Updated: Validation Session 1 - license/app id/GNOME 42+/KDE paste -->
<!-- Updated: Red Team Session 1 - backend handle async qua command channel + calloop; self-echo bằng owner; target capture; giới hạn + timeout; DoD = hàng X11 trong ma trận -->

## Overview
Định nghĩa abstraction backend (async, có ack) + implement X11 (watch, own selection, paste, target capture). Backend đầu tiên vì dễ test nhất.

## Requirements
- Functional: phát hiện mọi thay đổi CLIPBOARD do app khác tạo; đọc ưu tiên `UTF8_STRING` > `image/png` (D5); set clipboard (own selection, phục vụ request, INCR); paste qua XTest; capture cửa sổ đích (window id + class/instance).
- Non-functional: thread riêng, CPU idle ≈ 0 (event-driven); mọi lệnh có reply; đọc có giới hạn kích thước (phase 2) + **timeout 2s**.

## Architecture
```rust
pub enum ClipContent { Text(String), Image { png: Vec<u8> } }
pub struct AppIdentity { class: Option<String>, instance: Option<String>, app_id: Option<String> }
pub struct Target { id: TargetId /* X11 window | Meta window id | toplevel handle */, app: AppIdentity }
pub enum BackendEvent { Changed(ClipContent), Unavailable(String), Available }
pub enum PasteOutcome { Done, Unsupported, TargetMismatch }

// Handle dùng trên GTK main loop, mọi method async + có ack:
pub enum Backend { X11(ThreadHandle), DataCtl(ThreadHandle), Gnome(GnomeBackend) }
impl Backend {
    async fn set(&self, c: ClipContent) -> Result<()>;            // trả về khi đã own selection
    async fn capture_target(&self) -> Option<Target>;
    async fn paste(&self, t: &Target, k: PasteKey) -> Result<PasteOutcome>;
}
// ThreadHandle: async_channel<Cmd{.., reply: oneshot}> → thread chạy calloop (fd X11 + channel lệnh)
```
- Watch: `XFixesSelectSelectionInput(CLIPBOARD)` → `XFixesSelectionNotify`: **nếu `owner` == window của clipd → bỏ qua** (self-echo, không đọc lại dữ liệu); ngược lại `ConvertSelection(TARGETS)` → target ưu tiên → đọc property (INCR, cộng dồn có giới hạn + deadline).
- Owner: window ẩn cùng thread, `SetSelectionOwner`, `GetSelectionOwner` xác nhận rồi mới reply `Ok` cho `set`; trả lời `SelectionRequest` (TARGETS, UTF8_STRING, image/png, INCR khi lớn).
- Paste: kiểm tra `_NET_ACTIVE_WINDOW` == `target.id`, khác → `TargetMismatch`; XTest press/release theo `PasteKey`.
- Event → `async_channel` → main loop → app đẩy sang `StoreWriter` (decode/hash/thumbnail chạy trên worker, không trên main thread).

## Related Code Files
- Create: `crates/clipd/src/backend/{mod.rs,detect.rs,thread_handle.rs}`, `crates/clipd/src/backend/x11/{mod.rs,watch.rs,owner.rs,incr.rs,paste.rs,target.rs}`, `crates/clipd/src/ingest.rs` (worker: kiểm tra IHDR, decode, thumbnail 256px, hash → StoreWriter)

## Implementation Steps
1. `backend/mod.rs` + `thread_handle.rs` (Cmd/reply, calloop) + `detect.rs` (khung).
2. `watch.rs` với owner check, INCR + giới hạn + timeout.
3. `owner.rs` + `incr.rs`: own selection, xác nhận owner trước khi ack.
4. `target.rs`: `_NET_ACTIVE_WINDOW` → window id + `WM_CLASS` (instance, class).
5. `paste.rs`: keycodes qua `XKeysymToKeycode`, XTest.
6. `ingest.rs`: pipeline worker.
7. Điền hàng **GNOME X11** + **KDE X11 (smoke)** vào `docs/test-matrix.md`.

## Success Criteria (Definition of Done = hàng X11 trong ma trận pass)
- [ ] Copy text từ gedit/Firefox/terminal → vào store; copy do clipd set → không ghi lại
- [ ] Screenshot 4K (> 5MB) nhận đủ qua INCR; nguồn treo → timeout 2s, thread vẫn sống *(PNG 4K 8,3 MB qua INCR lưu đúng từng byte, file 0600; nguồn treo chưa kiểm)*
- [ ] `set` rồi Ctrl+V tay ở app khác → đúng nội dung (text + ảnh)
- [ ] XTest dán vào gedit; cửa sổ đích đổi → `TargetMismatch`

## Risk Assessment
- INCR dễ sai → test riêng ảnh lớn; tham khảo xclip/x11-clipboard crate.
- App chỉ offer target lạ (`text/html` only) → MVP bỏ qua, log debug.
