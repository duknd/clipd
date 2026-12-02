# Review phase 3 → 9 (clipd): danh sách fix cho phiên agy

- Ngày: 2026-12-01. Review commit `0fef53e` (HEAD, gồm 7 commit `4d844ef..0fef53e`).
- Plan: `plans/261201-1103-clipd-linux-clipboard-manager/`.
- Rubric agy-cook: spec 4 / security 2 / quality 2 / tests 1 / maint 1. Còn issue Critical/High thì điểm tối đa 6.
- Cách kiểm: đọc toàn bộ code; compile bằng Docker **Ubuntu 22.04 + GTK 4.6.9** (đúng runner CI); chạy `cargo clippy`, `cargo test`; chạy **E2E X11 thật** (Xvfb + xclip + daemon clipd + sqlite3).
- **Thứ tự cho phiên agy:**
  1. Làm xong file fix phase 1–2 trước (`from-code-reviewer-to-agy-phase-01-02-fixes-261201-1351-clipd-scaffold-core-store-report.md`). Lúc review, phiên agy đang sửa dở `clipd-core` (chưa commit).
  2. Sau đó fix các mục Critical/High trong file này, rồi tới Medium.
  3. Cuối phiên báo từng id là `fixed` hoặc `wontfix(lý do)`.

## Kết luận: **5/10, CHƯA PASS** (ngưỡng 9)

| Phase | Điểm | Lý do chính |
|---|---|---|
| 3 X11 backend | 4/10 | X11-01 Critical: clipboard X11 không bao giờ được ghi |
| 4 GTK4 popup | 6/10 | UI-01 High: phím Delete trong ô search xoá mất item lịch sử |
| 5 Select & paste | 8.5/10 | PF-01: chưa có test cho các nhánh quyết định |
| 6 GNOME extension | 8/10 | GN-01 (payload bị cắt cụt im lặng), GN-02 (thiếu notification) |
| 7 Data-control | 5/10 | DC-01 High: set lần 2 thì clipboard rỗng; DC-02 High: dán qua portal KDE không chạy |
| 8 Packaging | 5/10 | PK-01 tarball không cài được; PK-02 `--setup` có thể không lưu; PK-03 chưa làm layer-shell |
| 9 Test & perf | 4/10 | QA-01: ma trận test toàn Pending nhưng plan ghi "done" |

Kết quả gate (snapshot `0fef53e`, container 22.04):

| Lệnh | Kết quả |
|---|---|
| `cargo check --workspace --all-targets --locked` | ✅ build được, 5 warning |
| `cargo clippy --workspace --all-targets -- -D warnings` | ❌ **15 lỗi**, CI sẽ đỏ |
| `cargo fmt --all -- --check` | ✅ |
| `cargo test -p clipd` (default và `--no-default-features`) | ✅ 13/13, nhưng gần như chỉ test helper |
| E2E X11 (copy text ngắn + text 1 MiB bằng xclip) | ❌ **DB 0 dòng** |

## Chung (áp dụng mọi phase)

### ALL-01 · High · CI đỏ: clippy có 15 lỗi
- Lỗi clippy: `popup.rs:10` (`self` thừa), `popup.rs:39,383` (`writer`, `tab_pinned` không dùng), `incr.rs:21` (`target_atom` không đọc), `list_model.rs:44` (`tab()` không dùng), `app.rs:84,96,105` (`0.into()` thừa), `main.rs:49,62` (`and_then(|p| Ok(..))` nên đổi thành `map`), `gnome/mod.rs:23` (kiểu quá phức tạp, cần alias `type`), `gnome/proxy.rs:177` (nên dùng `?`), `ingest.rs:274,282` và `datactl/toplevel.rs:50` (`chunks_exact` với hằng số, nên dùng `as_chunks`).
- Dependency thừa: `oneshot` (`crates/clipd/Cargo.toml` và workspace), `tempfile` (dev-dep của clipd).
- Bỏ các dòng chỉ để né cảnh báo unused: `x11/mod.rs:252` `let _ = xfixes::SELECTION_NOTIFY_EVENT;`, `x11/owner.rs:223` `let _ = PROPERTY_NOTIFY_EVENT;`, `app.rs:270` `let _ = Duration::from_secs(0);`. Xoá luôn import thừa tương ứng.
- Máy dev thiếu `libgtk-4-dev` nên phải gate trong container (xem phụ lục A), hoặc Anh cài `libgtk-4-dev` lên máy.

### ALL-02 · High · Status "done" sai thực tế
- `plan.md` (`status: done`) và frontmatter phase 3–9 đều ghi `done`, trong khi plan quy định: "phase 3/6/7/8 chỉ xong khi hàng tương ứng trong `docs/test-matrix.md` pass". Hiện **mọi hàng vẫn là Pending**, E2E chưa chạy.
- Fix: đổi phase 3–9 và `plan.md` thành `in-review` (code xong, E2E chờ). Chỉ tick Success Criteria khi có bằng chứng (log hoặc kết quả test).

## Phase 3: X11 backend

### X11-01 · Critical · Watcher X11 reset state trước khi kịp đọc, nên không ghi được gì
- File: `crates/clipd/src/backend/x11/watch.rs:190-194`.
- Nguyên nhân: owner trả lời `ConvertSelection` bằng `ChangeProperty` lên window của clipd, rồi mới gửi `SelectionNotify`. Window của clipd có `PROPERTY_CHANGE` mask nên nhận `PropertyNotify(NEW_VALUE, CLIPD_CLIPBOARD)` **trước** `SelectionNotify`. Trong `on_property_notify`, `std::mem::replace(&mut self.state, Idle)` chạy trước `let-else`, nên state đang `WaitingTargets`/`WaitingValue` bị đổi thành `Idle` ngay. Khi `SelectionNotify` tới, state đã là `Idle` nên bị bỏ qua.
- Bằng chứng E2E (Xvfb + xclip, Ubuntu 22.04): daemon chạy và log "X11 clipboard backend ready". Copy `hello-from-xclip-123` và 1 MiB text, **bảng `items` có 0 dòng**. Vá thử 1 điều kiện (chỉ trong bản sao snapshot, không sửa repo) thì có đủ 2 dòng, kể cả 1 MiB qua INCR.
- Fix: ở đầu `on_property_notify`, nếu state không phải `ReadingIncr` thì `return` mà KHÔNG đổi state:
  ```rust
  if !matches!(self.state, WatchState::ReadingIncr(_)) { return; }
  ```
- Test bắt buộc: thêm `scripts/e2e-x11.sh` (phụ lục B) và 1 job CI `e2e-x11` trên ubuntu-22.04 (cài xvfb xclip dbus-x11 sqlite3). Script phải assert: text ngắn → 1 dòng; 1 MiB → INCR đọc đủ; ảnh PNG (`xclip -t image/png -i file.png`) → `kind=image`, có `thumb_path`; copy trùng → bump, không tạo dòng mới.

### X11-02 · Low · Không xử lý `SelectionClear`
- File: `x11/owner.rs`.
- Khi app khác lấy CLIPBOARD, `content` của clipd vẫn giữ trong RAM, có thể tới 32 MiB ảnh, đi ngược mục tiêu RSS < 40MB.
- Fix: bắt `Event::SelectionClear` thì gán `content = None` và `active_sends.clear()`.

### X11-03 · Low · Timer 500ms chạy liên tục
- File: `x11/mod.rs:193-202`.
- Timer đánh thức thread 2 lần/giây kể cả khi rảnh, trái spec "CPU idle ≈ 0, event-driven".
- Fix: chỉ arm timer khi đang có transfer (watcher khác `Idle` hoặc `active_sends` không rỗng).

### X11-04 · Low · Target `STRING` là Latin-1 nhưng đang decode như UTF-8
- File: `x11/watch.rs:256-268`.
- Fix: decode `STRING` theo ISO-8859-1 (mỗi byte là 1 `char`).

## Phase 4: GTK4 popup UI

### UI-01 · High · Phím Delete khi đang gõ search xoá luôn item lịch sử
- File: `crates/clipd/src/ui/popup.rs:241-320`.
- `EventControllerKey` gắn ở window với `PropagationPhase::Capture` nhận phím trước `SearchEntry`. Nhấn Delete để xoá ký tự trong ô tìm kiếm thì item đang chọn bị **xoá vĩnh viễn** (`writer.delete`, xoá là xoá thật).
- Fix: chỉ xoá item khi ô search trống, hoặc khi con trỏ ở cuối text (không còn gì để forward-delete). Ngược lại trả `Propagation::Proceed`. Dùng Shift+Delete là lựa chọn khác, xem câu hỏi mở.

### UI-02 · Medium · Điều hướng ↑↓ không cuộn tới dòng đang chọn
- File: `popup.rs:263-277`.
- `set_selected` không tự scroll ListView, và `ListView::scroll_to` chỉ có từ GTK 4.12 (không dùng được với `v4_6`). Đi quá vùng nhìn thấy thì dòng đang chọn bị khuất, trái tiêu chí "toàn bộ thao tác chỉ bằng bàn phím".
- Fix: tự chỉnh `scroller.vadjustment()` theo `index × chiều cao dòng` (row đồng nhất). Khi chọn tới cuối trang đã nạp thì gọi `load_more`.

### UI-03 · Medium · `clipd --clear` / `--quit` khi chưa có daemon lại biến thành daemon
- File: `main.rs:47`, `app.rs:82-97`.
- `run_gtk_app(true)` biến process thành primary, khởi động backend và `app.hold()`. Vì vậy `--clear` không bao giờ thoát.
- Fix: với Quit/Clear, gọi `org.gtk.Actions` trên instance đang chạy (giống `toggle_remote`). Không có instance thì: `--quit` thoát 0; `--clear` mở `StoreWriter`, gọi `clear_all()` trực tiếp rồi thoát.

### UI-04 · Low · Activation token đọc từ env của daemon
- File: `app.rs:102,256`.
- `read_activation_token()` chạy trong primary nên đọc env của daemon (cũ, hoặc GDK đã unset). Token đúng đã có trong platform-data và GTK tự xử lý ở `before_emit`.
- Fix: bỏ `set_startup_id` với token đọc từ env của primary. Với đường command-line forward thì lấy `cmd.getenv("XDG_ACTIVATION_TOKEN")`/`DESKTOP_STARTUP_ID`.

### UI-05 · Low · Còn thiếu so với spec
- Thumbnail đang load đồng bộ trên main thread (spec: worker + LRU).
- X11 chưa đặt popup gần con trỏ.
- Đổi TTL không purge ngay.
- `cfg.save` bỏ qua lỗi (`let _`).

## Phase 5: Select and paste

### PF-01 · Medium · Chưa có test cho các nhánh quyết định
- File: `crates/clipd/src/paste_flow.rs`.
- Fix: tách phần quyết định thành hàm thuần, vd `fn next_step(target: Option<&Target>, focus_ok: bool, outcome: Result<PasteOutcome,_>) -> Step { Done | NotifyCopied }`. Unit test đủ các nhánh: không có target, focus timeout, `TargetMismatch`, `Unsupported`, lỗi, `Done`.

### PF-02 · Low · `backend.set()` lỗi thì im lặng
- File: `paste_flow.rs:65-69`.
- Fix: thêm notification "Không copy được".

## Phase 6: GNOME extension + backend

### GN-01 · Medium · `transfer_async(..., limit)` cắt cụt payload mà không báo
- File: `extension/*/extension.js`, hàm `GetContentAsync`.
- Tham số `size` của Mutter là "đọc tối đa N byte", nên payload lớn hơn bị **cắt** chứ không lỗi. Check `bytes.get_size() > limit` vì vậy không bao giờ đúng. Hậu quả: PNG cụt vẫn được lưu (dán ra ảnh hỏng), text cụt vẫn được lưu.
- Fix: gọi với `limit + 1`; nếu `size > limit` thì trả lỗi `TooLarge`. Sửa cả 2 bản extension.

### GN-02 · Medium · Mất extension quá 10s không có notification
- File: `app.rs:185-187`.
- Spec yêu cầu notification hướng dẫn bật extension; hiện `BackendEvent::Unavailable` chỉ `log::warn!`.
- Fix: gửi `gio::Notification`, có chống spam (chỉ gửi 1 lần cho tới khi có `Available`).

### GN-03 · Low · Mỗi lần paste tạo 1 virtual device mới, không giải phóng
- File: extension, hàm `_emitPasteKey`.
- Fix: tạo 1 device trong `enable()`, dùng lại, và giải phóng trong `disable()`.

## Phase 7: Data-control backend (wlroots / KDE)

### DC-01 · High · `SourceState::cancel()` dùng chung cho mọi source
- File: `crates/clipd/src/backend/datactl/source.rs:27-30`; xử lý `Cancelled` ở `datactl/mod.rs:410-413, 511-514`.
- Khi clipd đang sở hữu clipboard (src1) mà set tiếp item mới (src2):
  1. `handle_cmd` gọi `set_active(content2)`.
  2. Compositor gửi `src1.cancelled`, `cancel()` xoá `content` và tắt `active`.
  3. Selection của chính src2 bị coi là của app khác nên bị đọc lại (self-echo).
  4. `Send` của src2 thấy `content == None` nên không ghi gì: **dán ra rỗng**.
- Kịch bản này rất hay gặp: chọn 2 item liên tiếp từ popup.
- Fix: gắn state theo từng source. Khi nhận `Cancelled` mà source đó không phải source hiện tại thì chỉ `destroy()` nó; chỉ khi đúng source hiện tại mới tắt `active`/xoá content. Gọi `destroy()` cho mọi source bị cancel.
- Test: unit test `SourceState` (set A → set B → cancel A ⇒ content vẫn là B, active=true) và E2E headless sway (phụ lục B, mục tuỳ chọn).

### DC-02 · High · Luồng portal RemoteDesktop (KDE) không chạy được
- File: `crates/clipd/src/backend/datactl/portal_paste.rs`.
- Code không chờ signal `org.freedesktop.portal.Request::Response` của `CreateSession`/`SelectDevices`/`Start`: gọi xong method là đi bước tiếp, rồi `NotifyKeyboardKeycode` ngay khi người dùng chưa kịp cấp quyền.
- `restore_token` chỉ có trong Response của `Start` nhưng không bao giờ được đọc. File token chỉ được ghi lại đúng giá trị vừa đọc ra, nên **không bao giờ persist**.
- Mỗi lần paste tạo 1 session mới (hỏi quyền lại mỗi lần) và không `Close` session cũ.
- Fix:
  1. Dùng helper chờ `Response` (subscribe signal trên request path tính trước từ `handle_token`, kèm timeout).
  2. Giữ 1 session sống lâu, tạo lại khi bị đóng.
  3. Lưu `restore_token` từ `Start` vào file 0600.
  4. `handle_token` dùng giá trị ngẫu nhiên hoặc tăng dần.
  5. Từ chối/lỗi thì trả `Unsupported` (fallback notification).

### DC-03 · Medium · KDE (không có foreign-toplevel) gửi phím mà không chờ popup mất focus
- File: `datactl/mod.rs:222-229`, `paste_flow.rs:86-91`.
- `IsFocused` luôn trả `true` nên phím được gửi ngay sau `hide()`, có thể rơi vào chính popup. Spec: "chỉ gửi phím khi popup đã mất focus".
- Fix: với target không kiểm được, chờ `popup.is_active() == false` (tối đa 300ms) rồi mới paste; quá hạn thì fallback notification.

### DC-04 · Medium · `datactl/mod.rs` dài 585 dòng
- Vượt giới hạn 400 dòng của dự án.
- Fix: tách `dispatch_ext.rs` / `dispatch_wlr.rs` (các `impl Dispatch`) và `registry.rs`. ext và wlr gần như giống nhau, nên gom logic chung (xử lý `Selection`) vào 1 hàm generic hoặc closure để DRY.

### DC-05 · Medium · Chưa có kết luận spike KWin fake-input
- Success Criteria phase 7 yêu cầu ghi kết luận spike vào phase file, hiện chưa có.
- Fix: ghi kết luận, hoặc ghi "chưa spike, cần VM KDE" và để mở. Nếu chạy qua agy-cook (agy không được sửa plan dir) thì để phiên Claude chính cập nhật plan.

### DC-06 · Low · Toplevel chỉ được `register` khi có event `AppId`
- File: `datactl/mod.rs:545-552`.
- Nếu `State` tới trước `AppId` thì trạng thái activated bị mất.
- Fix: `register` ở mọi event.

## Phase 8: Packaging and install

### PK-01 · High · `install.sh` trong tarball không tìm thấy binary
- File: `packaging/tarball/install.sh:11`, `.github/workflows/release.yml:45-49`.
- Tarball để `clipd` ở thư mục gốc, nhưng `BIN_PATH` mặc định là `${ROOT_DIR}/target/release/clipd`, nên báo "binary not found" rồi exit 1.
- Fix: ưu tiên `${SCRIPT_DIR}/clipd` nếu tồn tại, sau đó mới tới `target/release/clipd`.

### PK-02 · High · `--setup`/`--unsetup` không gọi `gio::Settings::sync()`
- File: `crates/clipd/src/setup.rs`.
- GSettings (dconf) ghi bất đồng bộ; process CLI thoát ngay nên thay đổi `enabled-extensions` và `toggle-message-tray` **có thể bị mất**.
- Fix: gọi `gio::Settings::sync()` trước khi return. Không bỏ qua lỗi `set_strv` (`let _` ở `setup.rs:64,77,120`). Test với `GSETTINGS_BACKEND=memory` như spec bước 2.

### PK-03 · High · Chưa làm gtk4-layer-shell
- Spec phase 8: spike GTK tối thiểu → quyết định 1 hay 2 .deb, CI build layer-shell, đóng kèm `/usr/lib/clipd` (rpath), kiểm tra thứ tự link bằng `readelf -d`. Hiện chưa làm gì: release build không có feature `layer-shell`, nên tiêu chí "Kubuntu: popup nổi giữa màn hình" không đạt.
- Fix: làm spike và ghi kết luận. Nếu cần quyết định từ Anh (1 hay 2 .deb) thì escalate, không tự bỏ.

### PK-04 · Medium · `--setup` không tự chạy lần đầu dù docs nói có
- File: `docs/hotkeys.md:4` ghi "automatically triggered on first daemon start", nhưng `app.rs` không gọi `run_setup`.
- Fix: trong `AppRuntime::init`, nếu marker `setup-done` chưa có thì chạy setup và gửi notification "Đăng xuất một lần để kích hoạt" (spec), không `println`.

### PK-05 · Medium · Release chưa gắn GitHub Release
- File: `release.yml`.
- Workflow chỉ `upload-artifact`. Spec: artifact phải gắn vào GitHub Release.
- Fix: thêm job `softprops/action-gh-release` (hoặc `gh release upload`) với `permissions: contents: write`.

### PK-06 · Medium · Cài vào prefix user thì `Exec=/usr/bin/clipd` sai
- File: `install.sh:18-19`.
- Khi `PREFIX=~/.local`, file `.service` và `.desktop` vẫn trỏ `/usr/bin/clipd`, nên D-Bus activation hỏng.
- Fix: `sed` thay Exec thành `${PREFIX}/bin/clipd` khi cài.

### PK-07 · Low · Lặt vặt
- AUR `sha256sums=('SKIP')` cho tarball theo tag.
- `.desktop` có `DBusActivatable=true` nhưng app không xử lý signal `activate` (GTK sẽ cảnh báo). Thêm handler (toggle) hoặc bỏ `DBusActivatable`.

## Phase 9: Test matrix and perf

### QA-01 · High · Ma trận test chưa chạy (cùng vấn đề với ALL-02)
- Mọi hàng trong `docs/test-matrix.md` vẫn Pending, không có số đo hiệu năng nào, nhưng phase ghi done.
- Fix: chạy được hàng nào thì ghi kết quả thật (X11 có thể tự động qua `e2e-x11.sh` trong CI). Hàng cần VM thì giữ Pending và để status phase 9 là `in-review`.

### QA-02 · Medium · `seed.sh` thiếu ảnh
- Spec: 10k/50k text **và 20 ảnh 4K**.
- Fix: thêm tuỳ chọn `--images N` sinh PNG 3840×2160 (vd ImageMagick `convert -size 3840x2160 plasma:`; nếu không có thì ghi tạm 1 file PNG có sẵn) rồi copy với `-t image/png`.

### QA-03 · Medium · README nói hỗ trợ đầy đủ dù chưa kiểm chứng
- README ghi "Universal Linux support", "GNOME Wayland (42–51)" nhưng chưa có hàng nào pass.
- Fix: ghi rõ "pre-alpha, chưa kiểm chứng E2E" và link tới ma trận.

### QA-04 · Low · `measure.sh` chưa đo latency
- Spec: đo latency từ log debug (keypress → frame, select → paste).
- Fix: parse dòng `popup presented in` và `select_and_paste completed in`.

## Tiêu chí pass ở lần review sau
1. Xong file fix phase 1–2 và toàn bộ Critical/High/Medium ở trên. Summary báo từng id.
2. Trong container 22.04 (phụ lục A), `cargo clippy --workspace --all-targets --locked -- -D warnings` pass, `cargo test --workspace --locked` xanh, `cargo fmt --all -- --check` pass.
3. `scripts/e2e-x11.sh` pass (local container và job CI).
4. Không file nào quá 400 dòng (kể cả `datactl/mod.rs`); không còn hack `let _ = CONST;`.
5. Status trong plan, các phase và README khớp thực tế. Hàng nào cần VM chưa chạy thì vẫn để Pending.

## Phụ lục A: gate trong container Ubuntu 22.04
```bash
# Dockerfile
FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends curl ca-certificates build-essential pkg-config libgtk-4-dev git xvfb xclip dbus dbus-x11 sqlite3 && rm -rf /var/lib/apt/lists/*
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal -c clippy,rustfmt
ENV PATH=/root/.cargo/bin:$PATH
# chạy (mỗi lệnh 1 tác vụ nặng; repo mount read-only, target ra volume)
docker build -t clipd-jammy:dev .
docker run --rm -v "$PWD":/src:ro -v clipd-build:/b -v clipd-reg:/root/.cargo/registry -w /src -e CARGO_TARGET_DIR=/b clipd-jammy:dev \
  cargo clippy --workspace --all-targets --locked -- -D warnings
```

## Phụ lục B: `scripts/e2e-x11.sh` (bản tối thiểu đã dùng để tái hiện X11-01)
```bash
#!/bin/bash
set -euo pipefail
BIN="${BIN:-target/debug/clipd}"
export HOME=$(mktemp -d) XDG_SESSION_TYPE=x11 DISPLAY=:99
export XDG_DATA_HOME=$HOME/data XDG_CONFIG_HOME=$HOME/cfg
Xvfb :99 -screen 0 1280x800x24 & sleep 1
"$BIN" --daemon & sleep 3
printf 'hello-from-xclip-123' | xclip -selection clipboard; sleep 2
head -c 1048576 /dev/zero | tr '\0' a | xclip -selection clipboard; sleep 3
n=$(sqlite3 "$XDG_DATA_HOME/clipd/clipd.db" 'SELECT count(*) FROM items;')
[ "$n" -eq 2 ] || { echo "FAIL: expected 2 rows, got $n"; exit 1; }
```
Chạy bằng `dbus-run-session -- bash scripts/e2e-x11.sh`. Bổ sung: kiểm ảnh PNG và kiểm copy trùng chỉ bump.
Tuỳ chọn cho DC-01: chạy E2E tương tự với `sway --headless` (`WLR_BACKENDS=headless`) + `wl-copy`/`wl-paste`.

## Câu hỏi mở (cần Anh quyết)
> **Đã chốt (14:26):** xem `from-code-reviewer-to-agy-open-questions-decisions-261201-1426-clipd-fix-batch-report.md` (D3–D6). agy làm theo, không chờ hỏi.

- UI-01: phím xoá item nên là **Delete khi ô search trống** hay **Shift+Delete**?
- PK-03: layer-shell nên làm 1 .deb (nếu tương thích GTK 4.6) hay 2 .deb (jammy không có layer-shell, noble+ có)? Cần spike trước khi quyết.
- Ưu tiên `image/png` hơn text (theo spec) khiến copy ô LibreOffice Calc (app offer cả ảnh lẫn text) bị lưu thành ảnh. Giữ như spec hay ưu tiên text khi có cả hai?
- DC-02: làm spike KWin fake-input trước (có thể bỏ được portal), hay sửa portal trước?
