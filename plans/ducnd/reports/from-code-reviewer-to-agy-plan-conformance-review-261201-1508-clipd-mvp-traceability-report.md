# Review đối chiếu plan.md (clipd): trace từng yêu cầu

- Ngày: 2026-12-01 15:10. Phạm vi: `HEAD 3cbb2ca` (6 commit fix) + working tree chưa commit lúc 15:01 (`release.yml`, `build.rs`, `Cargo.toml`, `docs/install.md`, `phase-08`).
- Nguồn chuẩn: `plans/261201-1103-clipd-linux-clipboard-manager/plan.md` + 9 file phase.
- Cách kiểm: đối chiếu từng mục trong plan với code, rồi đo thật trong container Ubuntu 22.04 (Xvfb, build release):
  - RAM / CPU / latency với 1k và 50k item.
  - `--setup` / `--unsetup` chạy với GSettings thật (keyfile backend).
  - Build + cài `.deb`.
  - Build `--features layer-shell` trên Ubuntu 26.04 và kiểm tra thứ tự link.
  - Mốc so sánh: app GTK4 tối thiểu, và một daemon chỉ dùng gio.
- **Anh đã chốt (15:08): "RAM ít càng tốt"**. Đề xuất D7 ở mục F làm theo ưu tiên này.

## Kết luận

| Nhóm | Kết quả |
|---|---|
| Quyết định đã chốt trong plan (10 mục) | ✅ 10/10 đúng. Chỉ thiếu SPDX ở các file `.sh` (Low) |
| Acceptance MVP (5 nhóm) | ✅ 2 · ⚠️ 1 · ❌ 1 · ⏳ 1 (cần VM) |
| Red-team (15 phát hiện) | ✅ 12 · ⚠️ 2 (#6, #7) · ❌ 0 · (#7 liên quan RAM, xem F) |
| Văn bản plan | ⚠️ 6 chỗ lệch với code / quyết định mới (mục E) |

**Điểm nặng nhất: tiêu chí "Idle RAM < 40MB" FAIL.** Đo được 87 MB khi rảnh và 208 MB sau khi mở popup. App GTK4 tối thiểu đã là 82 MB / 185 MB, nghĩa là riêng clipd chỉ thêm khoảng 5 MB. **Với kiến trúc 1 tiến trình GTK, mục tiêu này không thể đạt.** Cần D7 (đổi kiến trúc).

## A. Quyết định đã chốt trong plan.md

| Quyết định | Trạng thái | Bằng chứng |
|---|---|---|
| GPL-3.0-or-later | ✅ | `LICENSE` + SPDX ở mọi `.rs` / `.js`. Thiếu SPDX ở `scripts/*.sh` và `packaging/tarball/*.sh` (Low) |
| App ID `io.github.duknd.Clipd` | ✅ | Nhất quán: `APP_ID`, `.desktop`, `.service`, extension (`DAEMON_NAME`, `.Shell`, `.Error.*`) |
| GNOME 42+ (2 UUID) | ✅ | `metadata.json` legacy 42–44, ESM 45–51 |
| Rust + GTK4 (4.6) | ✅ | Build + clippy chạy trên GTK 4.6.9 (22.04) |
| 3 backend | ✅ | `backend/detect.rs` → x11 / gnome / datactl |
| 1 DB `~/.local/share/clipd/clipd.db`, giữ qua reboot | ✅ | `paths.rs`, WAL, test reopen |
| TTL mặc định 24h (off / 1h / 12h / 24h / 7d) + "Xoá tất cả" giữ pin | ✅ | `ttl.rs`, `config.rs`, test `pin_persists_across_clear_all_and_ttl` |
| Pin vĩnh viễn | ✅ | TTL và `clear_all` loại `pinned=1` |
| Không lọc dữ liệu nhạy cảm | ✅ | Không có code lọc |
| Đóng gói deb / rpm / AUR / tarball | ✅ / ⏳ | `.deb` build + cài OK trong container. rpm, AUR, tarball chưa chạy thật (xem B5) |

## B. Acceptance criteria (MVP)

| # | Tiêu chí | Trạng thái | Bằng chứng / ghi chú |
|---|---|---|---|
| 1 | 6 môi trường + Kubuntu: copy text/ảnh, Super+V → chọn → dán đúng cửa sổ, terminal Ctrl+Shift+V, fallback | ⏳ | Mới tự động được X11 (`e2e-x11.sh`: text, dedup, 1 MiB INCR, PNG + thumbnail). Các hàng GNOME / KDE / Sway / Hyprland / Kubuntu cần VM |
| 2 | Pin + search không dấu / substring; TTL; reboot giữ; clear giữ pin | ✅ | Test core: `duong`, `tieng viet`, substring URL, pin cũ với query ngắn |
| 3 | Bảo mật: chỉ clipd gọi API extension; file 0600; xoá là xoá thật | ✅ | `_requireDaemon` + `verify.rs`; test 0600/0700 (kể cả `-wal` / `-shm`); xoá sạch WAL + FTS, có mutation check (tắt secure-delete thì test FAIL) |
| 4a | **Idle RAM < 40MB (1k & 50k)** | ❌ | **87 MB** khi rảnh (1k), 208 MB khi mở popup (50k: 210 MB), đóng popup không giảm. Với `GSK_RENDERER=cairo`: 86 / 101 MB |
| 4b | CPU ≈ 0 | ✅ | 0 tick / 10 giây khi rảnh (1k và 50k) |
| 4c | Phím → popup < 100ms | ⚠️ | `clipd --toggle` (gọi D-Bus) 7–8 ms ✅, nhưng **`present_with_target` mất 225–550 ms**, trong khi GTK4 tối thiểu cold start tới frame đầu chỉ 63 ms (cairo) / 93 ms (GL). Phần chậm nằm trong code clipd, cần profile (F.6) |
| 4d | Search 10k < 20ms, 50k < 50ms | ✅ | Bench release 50k: `list_recent` 0.05 ms, query ngắn 0.39 ms, FTS rộng 36.98 ms |
| 4e | Chọn → dán < 150ms | ⏳ | Cần desktop thật (log `select_and_paste completed in`) |
| 5a | Cài `.deb`, autostart | ✅ | `apt install` OK; đủ file (binary, `.desktop`, `.service`, autostart, icon, 2 UUID, gschema, `copyright`); schema đã compile (`gsettings list-schemas`) |
| 5b | `clipd --unsetup` trả lại trạng thái cũ | ✅ | E2E với keyfile backend: setup thêm 2 UUID + bỏ `<Super>v`; chạy setup lần 2 giữ nguyên; unsetup trả đúng `['ubuntu-dock@…']` và `['<Super>v','<Super>m']` |
| 5c | rpm / AUR / tarball | ⏳ / ⚠️ | Chưa build thật. **rpm không ship file LICENSE** (`[package.metadata.generate-rpm].assets` không có), trái phase 8 "LICENSE trong mọi package" |

## C. Red-team 15 phát hiện: đã áp dụng chưa

| # | Nội dung | Trạng thái |
|---|---|---|
| 1 | Xác thực D-Bus extension | ✅ sender = owner `io.github.duknd.Clipd`; key enum; `PasteInto` ≤ 2s sau `SetContent` |
| 2 | Hotkey → focus GNOME | ✅ code (launch context + MetaWindow + token). ⏳ VM |
| 3 | Ước lượng / test dồn cuối | ✅ ma trận theo từng phase; status `in-review` trung thực |
| 4 | GNOME 51 API + vòng đời extension | ✅ dò `global.stage?.context?.get_backend?.()`; pause khi mất `.Shell`. ⏳ VM GNOME 51 |
| 5 | Cài extension / gỡ sạch / phím message tray | ✅ (E2E setup/unsetup ở B5b) |
| 6 | Việc nặng trên main thread | ⚠️ writer / ingest / backend đã ra thread riêng. **Còn trên main thread:** load thumbnail (`thumb_cache.rs`), đọc file ảnh tới 32 MiB trong `paste_flow.rs`, và ~200 ms trong `present_with_target` |
| 7 | Ảnh / RAM vượt 40MB | ⚠️ / ❌ thumbnail lúc insert, LRU 64, phân trang 200 đều ✅. Nhưng RAM tổng FAIL (B4a), xem D7 |
| 8 | Backend async có ack; thứ tự set → phím | ✅ |
| 9 | Self-echo theo owner | ✅ X11 owner window; datactl generation + unit test; GNOME `_ownSource` |
| 10 | Chỉ dán khi focus khớp target | ✅ X11 / datactl `is_focused`; GNOME `PasteInto` chờ `focus-window`; KDE chờ popup mất focus |
| 11 | Tên terminal X11 vs Wayland | ✅ danh sách default + so sánh không phân biệt hoa thường |
| 12 | layer-shell / CI runner | ✅ CI 22.04; D4 2 gói; **thứ tự link đã kiểm thật trên 26.04: `libgtk4-layer-shell` (NEEDED #1) đứng trước `libgtk-4` (#2) → OK** |
| 13 | Giới hạn + timeout input | ✅ X11 2s, pipe 2s, GNOME `limit + 1` + 2s |
| 14 | 0600, xoá thật, token portal 0600 | ✅ |
| 15 | Search `đ`, trigram trong schema v1 | ✅ |

## D. Yêu cầu từng phase còn thiếu

| Phase | Yêu cầu | Trạng thái | Mức |
|---|---|---|---|
| 3 | Điền hàng **GNOME X11** + **KDE X11 (smoke)** vào ma trận | Chỉ có hàng gộp "X11 (XFCE / i3 / GNOME X11)"; thiếu KDE X11 | Low |
| 4 | Frame đầu < 50ms trong instance | ❌ 225–550 ms | **High** (gộp vào D7 / F.6) |
| 4 | Thumbnail load async trên worker | ❌ đang đồng bộ | Medium (red-team #6) |
| 4 | X11 đặt popup gần con trỏ | ❌ | Low |
| 4 | 50k item: RSS không tăng theo số item | ✅ 208 → 210 MB (không phụ thuộc số item, nhưng mức nền cao) | — |
| 5 | `wait_focus_on` dựa trên event focus, không sleep cố định | ⚠️ đang poll 15 ms | Low |
| 7 | Hàng **KDE 6.0–6.4 (wlr)** trong ma trận | Thiếu (chỉ có 6.5+) | Low |
| 8 | LICENSE trong mọi package | ❌ rpm | Medium |
| 8 | Metadata gói | `description` thiếu trong `crates/clipd/Cargo.toml` (cargo-deb cảnh báo, Description rỗng) | Low |
| 9 | Kịch bản 20 ảnh 4K; latency khi đang ingest ảnh 4K | Chưa đo | Medium |
| 9 | Tag `v0.1.0` | Chưa (đúng, vì chưa pass ma trận) | — |

## E. Văn bản plan lệch với code / quyết định mới (cần sửa plan)

1. `plan.md` bảng Phases, dòng 8: "2 .deb jammy/noble" → sửa thành "jammy + layershell (26.04+)".
2. `plan.md` "Unresolved questions": spike KWin → "hoãn, cần VM KDE" (phase-07 đã ghi).
3. **D5 (ưu tiên text khi có cả text và ảnh) chưa ghi vào spec:**
   - `phase-03` dòng 18 vẫn ghi "`image/png` > `UTF8_STRING`".
   - `phase-06` (chọn mime) và `phase-07` ("PNG > UTF-8 text") cũng chưa sửa.
4. D3 (Delete khi ô search trống, Shift+Delete luôn xoá) chưa ghi vào `phase-04` dòng 24.
5. D1 (config sai → dùng mặc định, không ghi đè file) chưa ghi vào phase-02 / phase-04.
6. Mục "Quyết định đã chốt" trong `plan.md` cần thêm D1–D7, đánh dấu [đổi spec] cho D4, D5, D7.

## F. D7: Giảm RAM tối đa (Anh chốt "RAM ít càng tốt") [đổi kiến trúc]

### F.1 Số đo làm căn cứ (Xvfb, Ubuntu 22.04, release)

| Cấu hình | Rss | Pss | Anonymous |
|---|---|---|---|
| clipd hiện tại, rảnh (chưa mở popup) | 87 MB | 66 MB | 19 MB |
| clipd hiện tại, sau khi mở popup (GL) | 208 MB | 186 MB | 118 MB |
| clipd hiện tại, sau khi mở popup (cairo) | 101 MB | 80 MB | 31 MB |
| GTK4 tối thiểu, rảnh / có window (GL) | 82 / 185 MB | 60 / 161 MB | 19 / 98 MB |
| **Daemon chỉ gio + SQLite + 1 thread (không GTK)** | **7.8 MB** | 6.2 MB | 0.7 MB |

Thời gian từ lúc khởi động tiến trình tới frame đầu của GTK4 tối thiểu (list 20 dòng, cold start):
- GL: 344 ms lần đầu, sau đó ~93 ms.
- **cairo: ~63 ms** (ổn định cả 3 lần).

Kết luận: một tiến trình popup GTK mới bật khi cần **vẫn kịp ngân sách 100 ms** nếu dùng cairo và không có overhead lạ. RAM nền giảm khoảng **10 lần**.

### F.2 Kiến trúc mới
- **`clipd` (daemon):** `gio::Application` (không GTK), id `io.github.duknd.Clipd`. Giữ:
  - backend (x11 / datactl / gnome)
  - writer thread, TTL timer, first-run setup
  - notification (`gio::Notification`)
  - D-Bus action: `toggle`, `quit`, `clear`
  - **Không link GTK**: binary daemon không được có `libgtk-4` trong NEEDED (kiểm bằng `readelf` trong CI).
- **`clipd-popup` (UI):** crate mới `crates/clipd-popup`, chuyển `ui/*` sang đây.
  - Có feature `layer-shell` (chỉ ở crate này).
  - Đọc DB trực tiếp bằng `StoreReader` (read-only).
  - Mọi lệnh ghi đi qua action của daemon: `app.select(xb)` (id, paste?), `app.pin(xb)`, `app.delete(x)`, `app.clear`, `app.set-ttl(s)`, `app.set-paste-key(s)`. Giữ nguyên nguyên tắc 1 writer.
  - **Thoát ngay** khi ẩn (Esc, mất focus, chọn xong). Không giữ ấm (KISS). Chỉ thêm keep-alive nếu đo trên máy thật vượt 100 ms.
- **Luồng toggle:**
  1. `clipd --toggle` gọi action `app.toggle` (platform-data mang token).
  2. Daemon: nếu popup đang chạy → gửi lệnh ẩn (popup tự thoát). Ngược lại → `capture_target()` → spawn `clipd-popup` với env `XDG_ACTIVATION_TOKEN` / `DESKTOP_STARTUP_ID` lấy từ platform-data, và `GSK_RENDERER=cairo` nếu user chưa đặt.
  3. Daemon giữ `target`.
- **Luồng chọn:** popup gọi `app.select(id, paste)` rồi thoát. Daemon chạy `select_and_paste` (load_full → set có ack → touch → chờ focus về target → paste). Tiến trình popup đã thoát nên chắc chắn mất focus; trên KDE bước chờ còn đơn giản hơn.
- Extension GNOME **không đổi** (vẫn gọi `clipd --toggle` qua launch context).

### F.3 Mục tiêu mới (thay "Idle RAM < 40MB")
- Daemon rảnh: **RSS ≤ 15 MB** với 1k **và** 50k item, đo bằng `smaps_rollup`.
- Khi popup đóng: RAM quay về mức của daemon (không còn tiến trình GTK).
- Popup đang mở: ghi số đo (dự kiến khoảng 100 MB với cairo). Không đặt trần.
- Phím → frame đầu: **≤ 100 ms** đo bằng script (F.5), cả khi rảnh và khi đang ingest ảnh 4K.

### F.4 Việc phải làm
1. Tách crate `clipd-popup`. `clipd` bỏ dependency `gtk4`. Dời `ui/*`, `layer.rs`, `style.css` sang popup.
2. Thêm D-Bus action ở daemon kèm tham số kiểu GVariant. Popup gọi qua `gio::DBusConnection` (`org.gtk.Actions.Activate`, giống `toggle_remote`).
3. Daemon spawn / ẩn popup và giữ `target` cùng `activation token`.
4. Packaging: thêm binary `clipd-popup` vào deb / rpm / AUR / tarball. Kiểm thứ tự link layer-shell **trên binary popup**.
5. Cập nhật plan: phase 4 / 5 / 8 / 9 + acceptance (theo F.3), ghi D7 [đổi spec].

### F.5 Đo lường bắt buộc
Thêm `scripts/measure-lowmem.sh` (chạy được với Xvfb, đưa vào CI như `e2e-x11.sh`):
- RSS / Pss / Anonymous của daemon khi rảnh với 1k và 50k item (seed bằng `sqlite3` như script em đã dùng), và sau khi popup đóng.
- Phím → frame đầu: popup log `first frame after toggle: X ms`. Mốc thời gian lấy lúc daemon nhận `toggle`, truyền cho popup qua env, ghi khi tới tick callback đầu tiên.
- Assert: daemon ≤ 15 MB; frame đầu ≤ 100 ms (trên Xvfb ghi số đo; ngưỡng cứng áp dụng trên máy thật).
- Daemon không có `libgtk-4` trong `readelf -d`.

### F.6 Overhead 200 ms của `present_with_target`
- Cần làm cả khi chưa tách, vì trong tiến trình popup mới nó cộng thẳng vào thời gian cold start.
- GTK tối thiểu chỉ mất 63 ms cho cả việc khởi động, nên phần 225 ms thuộc về code clipd.
- Gắn log thời gian cho từng bước: `reload`, tạo row (`Picture` / `Label` wrap 2 dòng / icon `view-pin-symbolic`), CSS, `present`. Tìm điểm nóng, mục tiêu ≤ 30 ms phần app.

### F.7 Phương án tối thiểu (nếu chưa tách kịp)
Đặt `GSK_RENDERER=cairo` mặc định cho cửa sổ popup: 208 MB → 101 MB khi mở. Nhưng RAM nền vẫn ~87 MB, **không đạt** mục tiêu, nên chỉ là bước tạm.

## Việc cho phiên agy (theo thứ tự)
1. Commit phần đang dở của vòng 2 (`release.yml`, `build.rs`, `Cargo.toml`, `docs/install.md`, `phase-08`). Thứ tự link đã kiểm thật trên 26.04 → OK.
2. Làm **D7** (F.4 → F.6) dưới dạng phase mới `phase-10-low-memory-daemon-popup-split.md` (hoặc ghi vào phase 4 / 5 / 8). Có script đo F.5.
3. Sửa văn bản plan (mục E).
4. Medium: rpm LICENSE; thumbnail async; đọc ảnh trong `paste_flow` ra khỏi main thread; seed 20 ảnh 4K và đo khi đang ingest.
5. Low: SPDX `.sh`, `description` trong Cargo.toml, thêm các hàng còn thiếu vào ma trận (KDE X11, KDE 6.0–6.4 wlr, GNOME 42 X11), popup X11 gần con trỏ, focus theo event.
6. Gate như cũ (fmt / clippy / test / e2e-x11 / bench) + `measure-lowmem.sh`, commit theo nhóm, giữ `in-review`.

## Câu hỏi mở
- Theo ưu tiên RAM, popup sẽ **thoát ngay khi ẩn** (không giữ ấm). Nếu đo trên máy thật cold start > 100 ms, Anh chấp nhận thêm keep-alive ngắn (vd 10 s, tốn ~100 MB trong lúc đó) hay chấp nhận mở chậm hơn?
- Ai chạy các hàng VM của ma trận (GNOME 42 / 46 / 51, KDE 6, Sway, Hyprland, Kubuntu), và khi nào?
