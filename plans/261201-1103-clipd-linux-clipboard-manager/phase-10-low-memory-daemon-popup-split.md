# Phase 10: Low-memory daemon-popup split (D7)

**Status:** In review

## Context
Đo thực tế trên Ubuntu 22.04 cho thấy một tiến trình GTK4 đơn lẻ tốn ~87 MB RSS khi rảnh và ~208 MB sau khi mở popup (GL), vượt xa ngưỡng `< 40 MB`. Nguyên nhân là bản thân GTK4 + GLib/GL context đã chiếm ~82 MB. Theo ưu tiên "RAM ít càng tốt" (D7), tách UI ra tiến trình riêng `clipd-popup`.

## Architecture
- **`clipd` (daemon):** `gio::Application` thuần (ID `io.github.duknd.Clipd`), **không link `libgtk-4`**. Giữ backend watcher, `WriterHandle`, `StoreReader`, TTL timer, `gio::Notification`, và các GAction: `toggle`, `quit`, `clear`, `select(xb)`, `pin(xb)`, `delete(x)`, `set-ttl(s)`, `set-paste-key(s)`.
- **`clipd-popup` (UI):** crate `crates/clipd-popup`, giữ toàn bộ GTK4 UI (`layer-shell` feature chỉ ở crate này). Đọc DB trực tiếp qua `StoreReader`; mọi thao tác ghi gửi về daemon qua `org.gtk.Actions.Activate`.
- **Thoát ngay khi ẩn:** đóng khi nhấn `Esc`, mất focus, chọn xong item, hoặc nhận `toggle` lần 2. Mặc định đặt `GSK_RENDERER=cairo` nếu người dùng chưa cấu hình.
- **Async I/O & khởi động nhanh:**
  - `ThumbCache` decode thumbnail trên worker thread nền.
  - `paste_flow` đọc file ảnh trên background thread trước khi `backend.set`.
  - `PAGE_SIZE = 50` cho trang đầu tiên; gắn log `first frame after toggle: X ms`.

## Acceptance & Verification
- `readelf -d target/release/clipd` không chứa `libgtk-4`.
- `readelf -d target/release/clipd-popup` (với `--features layer-shell`) có `libgtk4-layer-shell` đứng trước `libgtk-4` và `libwayland-client`.
- `scripts/measure-lowmem.sh`:
  - Daemon rảnh RSS ≤ 15 MB với 1k và 50k item, và quay về ≤ 15 MB sau khi popup đóng.
  - Ghi nhận `first frame after toggle: X ms` (mục tiêu ≤ 100 ms trên máy thật).
