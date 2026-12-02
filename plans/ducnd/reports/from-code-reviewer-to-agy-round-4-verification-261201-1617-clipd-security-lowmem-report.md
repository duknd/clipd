# Review vòng 4 (clipd): kiểm chứng R3-01…R3-07

- Ngày: 2026-12-01 16:20. Commit `283b514` (`git archive`, sạch). Chạy trong container Ubuntu 22.04 / GTK 4.6.9 (Xvfb).
- Đã chạy: gate đầy đủ, 3 script của agy, và **bài kiểm tra tấn công + hành vi do reviewer tự viết** (gdbus giả mạo lời gọi, env token, SIGTERM, Esc, zombie).

## Kết luận: **9/10, PASS** (phạm vi code + kiểm thử tự động)

Không còn Critical / High / Medium. DoD của các phase vẫn chờ **ma trận VM** và **latency đo trên máy thật** (ngoài khả năng của container).

| Kiểm tra | Kết quả |
|---|---|
| `cargo fmt --check` | ✅ |
| `cargo clippy --workspace --all-targets -- -D warnings` | ✅ (R3-01 đã sửa) |
| `cargo test --workspace` | ✅ clipd 18, core 19 (1 ignored), popup 2 |
| Daemon không link GTK; mọi file ≤ 400 dòng | ✅ (dài nhất: `ingest.rs` 356) |
| `e2e-x11.sh` | ✅ PASS |
| `measure-lowmem.sh` | ✅ daemon rảnh **~10 MB** (1k và 50k), popup ~91 MB khi mở, đóng xong về 10 MB |
| `e2e-popup-flow.sh` | ✅ PASS (token, Shift+Enter, Esc không zombie, chặn `select` sai secret) |

## Bài kiểm tra của reviewer (đều đạt)

| Kịch bản | Kết quả |
|---|---|
| `gdbus` gọi `select` với secret đoán bừa, khi popup **đang đóng** | Bị từ chối (`rejected unauthorized app.select`); clipboard giữ nguyên `user-item` |
| Gọi `select` kiểu cũ `(xb)`, không có secret | Không có tác dụng |
| `select` secret sai + `delete` secret sai, khi popup **đang mở** | Cả 2 bị từ chối; clipboard không đổi; item của kẻ tấn công vẫn còn trong DB |
| `XDG_ACTIVATION_TOKEN=tok-xyz-123 clipd --toggle` khi daemon đang chạy | Env của popup có `XDG_ACTIVATION_TOKEN` và `DESKTOP_STARTUP_ID` = `tok-xyz-123` (R3-02 ✅) |
| Toggle lần 2 (SIGTERM) | Popup thoát và **được reap ngay** (không còn tiến trình) |
| Esc | Popup thoát và được reap ngay (R3-06 ✅) |

Các mục còn treo từ báo cáo đối chiếu plan đều đã xong:
- `description` trong Cargo.toml
- Ma trận đã thêm hàng GNOME 42 X11, KDE X11 smoke, KDE 6.0–6.4
- Thumbnail load trên thread riêng
- Đọc file ảnh trong `paste_flow` ra khỏi main thread
- `seed.sh` có ảnh 4K
- rpm có LICENSE
- SPDX ở các file `.sh`

## Còn lại: Low (không chặn pass)

1. **L1 · Secret dự đoán được khi lỗi:** `popup_spawn.rs:153-163`
   - Nếu mở `/dev/urandom` lỗi, code fallback sang `thời gian + pid` (đoán được).
   - `read_exact` lỗi bị bỏ qua, có thể ra secret toàn số 0.
   - Fix: dùng `libc::getrandom`; lỗi thì **không spawn popup** (fail closed) và log lỗi.
2. **L2 · Lộ secret qua session bus:** tiến trình cùng user có thể chạy `dbus-monitor` (`BecomeMonitor`) và đọc secret trong lời gọi `pin` / `delete` / `set-*` của popup (các lời gọi này không tiêu secret), rồi chen `select` trước khi user chọn.
   - Nằm trong mô hình "cùng user" mà red-team đã chấp nhận.
   - Nếu muốn chặn hẳn: chuyển kênh popup → daemon sang **socketpair kế thừa** thay cho D-Bus. Tuỳ chọn.
3. **L3 · Toggle 2 lần thật nhanh** trong lúc `capture_target` đang chạy có thể spawn 2 popup (`popup_spawn.rs:71-75` chỉ kiểm sau khi await).
   - Fix: đặt cờ "đang spawn" trước khi await.
4. **L4 · Latency:** first frame trong Xvfb đo được 126–170 ms (`measure-lowmem.sh`) và 76–80 ms (lần chạy lẻ). Mục tiêu ≤ 100 ms **cần đo trên máy thật**.
5. **L5 · Chạy tay `clipd-popup`** (không qua daemon) sẽ treo chờ stdin.
   - Fix: nếu stdin là TTY thì thoát với thông báo "chỉ được gọi bởi clipd".

## Bước tiếp theo
- Sửa L1 (rẻ, nên làm), L3 và L5. L2 tuỳ chọn.
- Chạy các hàng VM trong `docs/test-matrix.md` (GNOME 42 Wayland / X11, GNOME 46+, GNOME 51, KDE 6.0–6.4 / 6.5+, Sway, Hyprland, Kubuntu .deb, Fedora / Arch). Đo first frame trên máy thật bằng `scripts/measure-lowmem.sh` / log `first frame after toggle`.
- Giữ status `in-review` cho tới khi có kết quả ma trận. Sau đó tag `v0.1.0`.

## Câu hỏi mở
- Nếu trên máy thật first frame > 100 ms: giữ popup ấm khoảng 10 s (tốn ~90 MB trong lúc đó), hay chấp nhận mở chậm hơn?
- Ai chạy ma trận VM, và khi nào?


## Cập nhật 17:05: reviewer đã sửa L1, L3, L5 (chưa commit)

Theo yêu cầu "làm luôn" của Anh, phần sửa nằm ở working tree (2 file):
- **L1:** `crates/clipd/src/popup_spawn.rs`
  - `generate_secret_hex()` dùng `libc::getrandom`, trả `Option`.
  - Không lấy được entropy thì **không spawn popup** (fail closed) và log lỗi.
  - Bỏ fallback `thời gian + pid`.
- **L3:** `popup_spawn.rs`
  - Thêm cờ `spawning: Rc<Cell<bool>>`: toggle trong lúc đang `capture_target` / spawn thì bị bỏ qua.
  - Tách thân spawn ra `spawn_popup()`.
- **L5:** `crates/clipd-popup/src/main.rs`: stdin là TTY thì in hướng dẫn `clipd --toggle` và thoát với code 1, không treo nữa.
- **L2:** không làm. Đây là rủi ro "cùng user" red-team đã chấp nhận; đổi kênh sang socketpair tăng độ phức tạp mà không xứng.

Kiểm chứng trong container Ubuntu 22.04:

| Kiểm tra | Kết quả |
|---|---|
| `fmt --check` | ✅ |
| `clippy --workspace -D warnings` | ✅ |
| `test --workspace` | ✅ clipd 20 (thêm `generates_distinct_128_bit_hex_secrets`, `repeated_toggle_while_spawning_is_ignored`), core 19, popup 2 |
| `e2e-x11.sh`, `e2e-popup-flow.sh` | ✅ PASS |
| `measure-lowmem.sh` | ✅ PASS: daemon 9.8–10 MB; first frame 131–165 ms (Xvfb) |
| L5: chạy `clipd-popup` trong TTY | In thông báo, exit 1 ngay |
| L3: 3 lần `clipd --toggle` song song | Đúng **1** popup; toggle tiếp thì còn 0 |
| Gọi `select` giả mạo | Bị từ chối, clipboard không đổi |

Còn lại: ma trận VM và đo latency trên máy thật (L4).

## Cập nhật 2026-12-02 07:45: push, CI, gói .deb

- Đẩy lên nhánh `fix/popup-spawn-hardening`, mở PR #1 vào `master`. CI (ubuntu-22.04) **xanh**.
- Build `dist/clipd_0.1.0-1_amd64-jammy.deb` và cài trên Ubuntu 22.04 **sạch**:
  - `apt install` tự kéo đủ phụ thuộc; daemon không link GTK; không thiếu thư viện; `gschemas.compiled` có.
  - D-Bus activation (`StartServiceByName`) bật được daemon, RSS ~10 MB.
  - PNG 4K 8,3 MB qua INCR: lưu **đúng từng byte**, file 0600. Daemon lên 13 MB sau khi nhận ảnh.
  - 20 lần `clipd --toggle`: 20/20 đúng, 1 daemon, 0 zombie; first frame 71–79 ms (Xvfb).
  - Kill daemon rồi `clipd --toggle`: daemon + popup lên lại, lịch sử giữ nguyên; `--quit` dừng sạch.
- Đã tick checklist tương ứng trong phase 1, 4, 8 (ghi chú bằng chứng); phase 3 ghi chú phần INCR 4K.
- Docs: sửa tên gói trong `install.md` (`clipd_*-jammy.deb`); `hotkeys.md` thêm cảnh báo xung đột Super+V với Clipboard Indicator / Pano / GPaste.
- Phát hiện trên máy thật (GNOME 42.9 Wayland): Clipboard Indicator và Pano **cùng bind `<Super>v`**. Extension clipd không kiểm tra kết quả `addKeybinding`, nên cần tắt 2 extension kia (hoặc đổi `toggle-shortcut`) khi thử.
