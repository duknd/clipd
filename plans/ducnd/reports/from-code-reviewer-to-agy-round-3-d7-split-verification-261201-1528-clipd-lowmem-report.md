# Review vòng 3 (clipd): kiểm chứng D7 (tách daemon / popup)

- Ngày: 2026-12-01 15:30. Commit `99b4513` (`git archive`, sạch), chạy trong container Ubuntu 22.04 / GTK 4.6.9 (Xvfb).
- Bổ sung phần agy chưa chạy được trên host: clippy cho `clipd-popup`, `e2e-x11.sh`, `measure-lowmem.sh`, và **E2E luồng mới** (toggle → popup → phím → daemon set clipboard → app khác đọc ra).

## Kết luận: **8/10, CHƯA PASS** (3 High). D7 đạt mục tiêu RAM.

| Kiểm tra | Kết quả |
|---|---|
| `cargo fmt --check` | ✅ |
| `cargo clippy --workspace --all-targets -- -D warnings` | ❌ **`clipd-popup/src/main.rs:73` `type_complexity`**. Job CI `check` sẽ đỏ |
| `cargo test --workspace` | ✅ clipd 16, core 19 (1 ignored), popup 2 |
| `readelf -d clipd` | ✅ không có `libgtk-4` (chỉ gio / gobject / glib / libc …) |
| `e2e-x11.sh` | ✅ PASS |
| `measure-lowmem.sh` | ✅ PASS: **daemon rảnh 9.9 MB** (1k và 50k), popup 91 MB khi mở, **sau khi đóng 10 MB** |
| first frame sau toggle | ⚠️ 78 / 129 / 152 ms (Xvfb). Mục tiêu ≤ 100 ms trên máy thật |
| E2E luồng chọn | ✅ copy `first-item` → `second-item` → toggle → Down + Shift+Enter → `xclip -o` = `first-item` (daemon giữ CLIPBOARD X11, phục vụ client khác đúng) |
| Popup thoát sau Esc / chọn | ✅ có thoát (RSS 0), nhưng **thành zombie** tới lần toggle sau (R3-06) |

So với trước D7: daemon **87 MB → 9.9 MB** khi rảnh, và về lại 10 MB sau khi đóng popup.

## Còn mở

### R3-01 · High · clippy fail ở `clipd-popup`
- File: `crates/clipd-popup/src/main.rs:73`, `Rc<RefCell<Option<(AppPaths, Rc<StoreReader>, Rc<RefCell<Config>>)>>>`.
- Fix: thêm `type PopupRuntime = (AppPaths, Rc<StoreReader>, Rc<RefCell<Config>>);` rồi dùng `Rc<RefCell<Option<PopupRuntime>>>`.
- Từ giờ gate clippy phải chạy **`--workspace` trong container** (host thiếu GTK nên agy chỉ chạy `-p clipd-core -p clipd`, bỏ sót crate popup).

### R3-02 · High · Token kích hoạt bị mất ở đường toggle bình thường
- File: `crates/clipd/src/app.rs:224-233`.
- Hiện trạng: `toggle_action.connect_activate(... toggle_popup_parts(..., None))`.
- `clipd --toggle` (khi daemon đang chạy) gửi token trong **platform-data** của `org.gtk.Actions.Activate` (`toggle_remote.rs:36`). Trước đây GTK tự đọc platform-data ở `before_emit`; giờ daemon là `gio::Application` không có GTK nên **không ai đọc**. Popup được spawn mà không có `XDG_ACTIVATION_TOKEN`, nên trên GNOME Wayland / KDE / Sway có thể **không được focus** (chặn cướp focus). Như vậy trượt tiêu chí "Super+V: popup có focus ngay".
- Chỉ đường khởi động lần đầu (command-line, `cmd.getenv`) là có token.
- Fix (KISS): cho action `toggle` nhận tham số `s` (token, rỗng = không có). `try_remote_action("toggle")` gửi `[<"token">]`. Handler truyền token cho `toggle_popup_parts`.
- Test: unit test parse tham số. E2E: kiểm env của popup có `XDG_ACTIVATION_TOKEN` khi gọi `XDG_ACTIVATION_TOKEN=abc clipd --toggle` (đọc `/proc/<popup>/environ`).

### R3-03 · High (bảo mật) · Action `select` mở cho mọi tiến trình trên session bus
- File: `app.rs:260-302`; client ở `clipd-popup/src/daemon_client.rs`.
- `org.gtk.Actions` export **mọi** action. Một tiến trình cùng user có thể:
  1. tự đặt nội dung clipboard (vd `wl-copy 'rm -rf ~\n'`),
  2. chờ item đó vào history,
  3. gọi `Activate("select", [<(id, true)>], {})`.
- Daemon sẽ set clipboard rồi **gửi phím dán** vào `current_target`. Target này **không bao giờ bị xoá** sau khi popup đóng (target cũ vẫn dùng được). Nếu target là terminal thì nhận Ctrl+Shift+V, tức có thể chèn lệnh.
- Trên Wayland, app thường không có quyền gõ phím vào app khác; trên GNOME, đường này **đi vòng qua cơ chế xác thực sender của extension** (red-team #1, Critical) vì lời gọi `PasteInto` giờ đến từ chính daemon.
- Fix:
  1. Mỗi lần spawn popup, daemon tạo secret ngẫu nhiên 128-bit và gửi cho popup qua **pipe kế thừa (stdin)**, không qua env (`/proc/<pid>/environ` đọc được).
  2. `select` đổi thành `(xbs)`. Daemon chỉ chấp nhận khi popup đó **đang sống** và secret khớp; dùng một lần.
  3. `current_target.take()` khi dùng, và xoá target khi popup thoát.
  4. `pin` / `delete` / `set-*` nên dùng cùng secret cho đồng nhất. Riêng `toggle` / `quit` / `clear` giữ public (CLI cần, và không gõ phím).
- Test: gọi `gdbus call ... Activate select` không có / sai secret thì daemon **không** set clipboard (kiểm bằng `xclip -o` không đổi).

### R3-04 · Medium · `crates/clipd/src/app.rs` dài 475 dòng (> 400)
- Fix: tách `app_actions.rs` (đăng ký action) và `popup_spawn.rs` (spawn, reap, target, secret).

### R3-05 · Medium · App id của popup lệch với docs window rule
- Popup dùng `io.github.duknd.ClipdPopup` (`clipd-popup/src/main.rs:69`), nhưng `docs/hotkeys.md:18,25` vẫn đặt float cho `io.github.duknd.Clipd`. Trên Sway / Hyprland popup sẽ bị tile thay vì nổi.
- Fix: sửa docs theo app id mới (Hyprland `class:^(io.github.duknd.ClipdPopup)$`, Sway `app_id="io.github.duknd.ClipdPopup"`).

### R3-06 · Low · Popup thoát xong thành zombie tới lần toggle sau
- Bằng chứng: `ps` thấy `Z` sau khi Esc; chỉ được `try_wait` dọn khi toggle lần nữa.
- Fix: `glib::child_watch_add_local(pid, …)` khi spawn, để reap ngay và xoá `current_target` / secret (gộp với R3-03).
- Toggle khi popup đang mở hiện dùng `kill()` (SIGKILL). Nên gửi SIGTERM (hoặc action `hide` của popup) để popup thoát gọn.

### R3-07 · Low · Đo latency
- `measure-lowmem.sh` toggle ngay sau khi daemon vừa khởi động (cache nguội). Nên toggle khởi động 1 lần rồi mới đo, và lấy median 3–5 lần.
- Mục tiêu ≤ 100 ms phải xác nhận trên máy thật; Xvfb chỉ ghi số tham khảo.

## Việc cho phiên agy
1. R3-01, R3-02, R3-03 (High), rồi R3-04, R3-05, sau đó R3-06, R3-07.
2. Gate **trong container** (phụ lục A của file phase 3–9): `fmt`, `clippy --workspace`, `test --workspace`, `e2e-x11.sh`, `measure-lowmem.sh`.
3. Thêm `scripts/e2e-popup-flow.sh` theo luồng em đã chạy (xvfb + xdotool, cài `xdotool` trong CI), gồm:
   - Shift+Enter (copy-only) → `xclip -o` đúng item;
   - Esc → popup thoát và không còn zombie;
   - `gdbus` gọi `select` không có secret → bị từ chối (R3-03);
   - token được truyền vào env của popup (R3-02).
4. Commit theo nhóm, giữ `in-review`.

## Câu hỏi mở
- Câu hỏi ở báo cáo trước vẫn còn: nếu đo trên máy thật mà first frame > 100 ms, Anh muốn giữ popup ấm khoảng 10 s (tốn ~90 MB trong lúc đó) hay chấp nhận mở chậm hơn?
