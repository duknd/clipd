# Review vòng 2 (clipd): kiểm chứng phần agy đã fix

- Ngày: 2026-12-01. Review **working tree đang sửa dở** (agy vẫn đang làm, **chưa commit**: 61 file thay đổi so với `0fef53e`).
- Snapshot dùng để chấm: **14:38:12**. Có xem thêm snapshot 14:35 để so sánh.
- Cách kiểm:
  - Đọc diff.
  - Chạy gate trong container Ubuntu 22.04 / GTK 4.6.9.
  - Chạy E2E X11 (Xvfb + xclip).
  - Mutation check cho test secure-delete.
  - Bench release.
  - Kiểm tra thực tế: NEEDED của binary, gói trên `ubuntu:26.04`, CLI của `cargo-deb 3.8.0`.
- Tiếp nối 3 file trước: `…phase-01-02-fixes…`, `…phase-03-09-fixes…`, `…open-questions-decisions…`.

## Kết luận: **8/10, CHƯA PASS** vì còn 2 High ở release workflow (phase 8)

Các phase khác đạt ngưỡng 9 về code và gate tự động. E2E trên GNOME / KDE / Sway / Hyprland vẫn cần VM; status `in-review` đã ghi đúng điều này.

| Phase | Điểm | Ghi chú |
|---|---|---|
| 1 Scaffold | 9.5 | build + clippy GTK 4.6 trong container ✅ (CI GitHub chờ push) |
| 2 Core | 9.5 | P2-01…11 đã fix; mutation check đạt; bench đạt |
| 3 X11 | 9 | E2E X11 pass (text, dedup, 1 MiB INCR, PNG + thumb) |
| 4 UI | 9 | UI-01 (theo D3), UI-02, UI-03, UI-04 đã fix; còn Low UI-05 |
| 5 Paste flow | 9.5 | `decide_paste_step` + test; báo lỗi khi set thất bại |
| 6 GNOME | 9 | GN-01 (`limit + 1`), GN-02, GN-03 đã fix; E2E chờ VM GNOME |
| 7 Data-control | 9 | DC-01 (generation), DC-02 (Response + session + token), DC-03, DC-04 (tách file), DC-05 (ghi hoãn spike) |
| 8 Packaging | **6** | **R2-01, R2-02 (High): job release layer-shell / rpm sẽ fail** |
| 9 Test & perf | 9 | status trung thực, README pre-alpha, seed có ảnh, measure đo latency |

## Bằng chứng gate (snapshot 14:38:12, container 22.04)

| Lệnh | Kết quả |
|---|---|
| `cargo fmt --all -- --check` | ✅ |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | ✅ (trước là 15 lỗi) |
| `cargo test --workspace --locked` | ✅ tất cả pass (18 + 5 + 4 + 3 + 7; 1 ignored là bench) |
| `cargo test -p clipd-core --release -- --ignored` | ✅ 50k: `list_recent` 0.05 ms, query ngắn 0.39 ms, FTS rộng 36.98 ms |
| `dbus-run-session -- bash scripts/e2e-x11.sh` | ✅ PASS (text ngắn, dedup bump, 1 MiB INCR, PNG thumbnail) |
| Mutation: tắt `secure-delete` trong `schema.rs` | ✅ test FAIL đúng chỗ: `deleted trigram 'qzx' leaked` |

## Đã fix (đã kiểm bằng code và gate)

- **Phase 1–2:**
  - P1-01 (build GTK đã verify)
  - P2-01 (`delete` gọi checkpoint)
  - P2-02 (test trigram + đối chứng; mutation check đạt)
  - P2-03 (`checkpoint_truncate() -> bool` + test busy)
  - P2-04 (index `(pinned, last_used_at, id)` + test EXPLAIN)
  - P2-05, P2-06 (bench `#[ignore]` có `reason`), P2-07, P2-08, P2-09 (`SkippedEmpty`), P2-10, P2-11
- **Chung:** ALL-01 (clippy sạch, bỏ dep thừa), ALL-02 / QA-01 (status `in-review` + hàng X11 trong ma trận ghi Pass có dẫn chứng).
- **X11:** X11-01, X11-02 (`SelectionClear`), X11-03 (timer chỉ bật khi có transfer, bật sau khi drain event), X11-04 (Latin-1).
- **UI:** UI-01 theo D3 (`should_delete_item`; README có ghi phím), UI-02 (`scroll_selection_into_view` + `load_more`), UI-03 (action `quit` / `clear` + fallback mở `StoreWriter`), UI-04 (`cmd.getenv`).
- **Paste:** PF-01, PF-02.
- **GNOME:** GN-01, GN-02 (notification 1 lần, reset khi `Available`), GN-03.
- **Data-control:**
  - DC-01: generation lưu trong user-data của từng source, `destroy()` khi cancel, có unit test.
  - DC-02: subscribe trước khi gọi, chờ `Response` có timeout, cache session, lưu `restore_token`.
  - DC-03, DC-04 (tách `dispatch_ext.rs`, `dispatch_wlr.rs`, `registry.rs`), DC-05.
- **Packaging:** PK-01, PK-02 (`gio::Settings::sync()` + bỏ `let _`), PK-04 (setup lần đầu + notification), PK-05 (publish GitHub Release), PK-06 (sed Exec), PK-07 (handler `activate`).
- **Test & perf:** QA-02, QA-03, QA-04.
- **Quyết định:** D1 (`load_config_lenient` + test không ghi đè file), D2, D3, D5 (`choose_format` dùng chung cho cả 3 backend + test), D6 (ghi vào phase-07). D4 làm được phần lớn, nhưng còn lỗi R2-01 và R2-02 bên dưới.

## Còn mở

### R2-01 · High · Bước kiểm tra thứ tự link trong release luôn fail
- File: `.github/workflows/release.yml`, job `build-deb-layershell` và `build-rpm` (dòng tính `L_WL`).
- Bằng chứng: `readelf -d` của binary clipd hiện tại chỉ NEED `libgtk-4`, `libgio`, `libgobject`, `libglib`, `libgcc_s`, `libm`, `libc`. **Không có `libwayland-client`**, vì crate `wayland-client` chạy backend pure-Rust; libwayland chỉ được nạp gián tiếp qua `libgtk-4`.
- Hậu quả: `L_WL` rỗng nên `test -n "$L_WL"` fail, cả 2 job fail, `publish-release` (needs mọi job) **không bao giờ chạy**.
- Fix: so vị trí của layer-shell với `libgtk-4` (lib nạp `libwayland-client`). Chỉ so với `libwayland-client` khi lib này có mặt:
  ```bash
  NEEDED="$(readelf -d target/release/clipd | grep NEEDED)"
  L_LS=$(grep -n 'libgtk4-layer-shell' <<<"$NEEDED" | cut -d: -f1 | head -n1)
  L_GTK=$(grep -n 'libgtk-4\.so' <<<"$NEEDED" | cut -d: -f1 | head -n1)
  L_WL=$(grep -n 'libwayland-client' <<<"$NEEDED" | cut -d: -f1 | head -n1)
  test -n "$L_LS" && test -n "$L_GTK" && test "$L_LS" -lt "$L_GTK"
  [ -z "$L_WL" ] || test "$L_LS" -lt "$L_WL"
  ```
- Nếu layer-shell đứng sau `libgtk-4`: đặt link sớm bằng `build.rs` (`cargo:rustc-link-arg-bins=-Wl,--no-as-needed,-lgtk4-layer-shell,--as-needed`) khi bật feature `layer-shell`, rồi kiểm lại.

### R2-02 · High · `cargo deb --deb-depends` không tồn tại
- File: `release.yml`, job `build-deb-layershell`.
- Bằng chứng: `cargo deb --help` của **cargo-deb 3.8.0** (bản `cargo install --locked` cài) chỉ có `--variant`, `-F/--features`… Không có `--deb-depends`, nên job lỗi "unexpected argument".
- Fix:
  1. Bỏ `--deb-depends …` và `-- --features layer-shell` (thừa khi đã `--no-build`).
  2. `depends = "$auto, libgtk-4-1"` đã đủ, vì dpkg-shlibdeps tự thêm `libgtk4-layer-shell0` từ NEEDED. Nếu muốn ghi tường minh thì dùng `[package.metadata.deb.variants.layershell]` + `cargo deb --variant layershell --no-build`.
  3. Thêm assert: `dpkg-deb -f artifacts/*-layershell.deb Depends | grep -q libgtk4-layer-shell0`.

### R2-03 · Medium · Gói `layershell` build trên 26.04 nhưng docs ghi "24.10+"
- File: `docs/install.md:8` và ghi chú D4 trong phase-08.
- Binary build trên 26.04 cần glibc của 26.04, nên trên 24.10–25.10 sẽ báo `GLIBC_x.y not found`. Đến 12/2026 thì 24.10–25.10 đều đã EOL.
- Đã xác nhận: `ubuntu:26.04` (resolute) có `libgtk4-layer-shell-dev 1.3.0-1`.
- Fix: đổi docs thành **"Ubuntu / Kubuntu 26.04+"**. 24.04 dùng gói `jammy` (không có layer-shell).

### R2-04 · Low · `app.rs` dài 385 dòng, sát giới hạn 400
- Fix: tách phần đăng ký action (`toggle` / `quit` / `clear`) sang `app_actions.rs` trước khi thêm tính năng mới.

### Low còn lại (không chặn)
- UI-05: thumbnail load đồng bộ trên main thread, X11 chưa đặt popup gần con trỏ, đổi TTL không purge ngay.
- P2-12: chưa tách `media.rs`.

## Việc cần làm để pass
1. Fix R2-01, R2-02, R2-03.
2. **Chạy thử 2 job release trong container trước khi push tag** (chưa ai chạy được bản `--features layer-shell`):
   ```bash
   docker run --rm -v "$PWD":/src:ro -v clipd-ls-build:/b -w /src -e CARGO_TARGET_DIR=/b ubuntu:26.04 bash -c '
     apt-get update -qq && apt-get install -y -qq --no-install-recommends curl ca-certificates build-essential pkg-config libgtk-4-dev libgtk4-layer-shell-dev binutils >/dev/null &&
     curl -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal && . "$HOME/.cargo/env" &&
     cargo build --release --locked -p clipd --features layer-shell && readelf -d /b/release/clipd | grep NEEDED'
   ```
   Dán output NEEDED vào summary, chứng minh layer-shell đứng trước `libgtk-4`.
3. Chạy lại gate (fmt / clippy / test / e2e-x11) rồi **commit theo nhóm** (hiện 61 file chưa commit), ví dụ:
   - `fix(core): …`
   - `fix(x11): …`
   - `fix(wayland): …`
   - `fix(gnome): …`
   - `fix(ui): …`
   - `fix(packaging): …`
   - `ci: …`
   - `docs: …`
4. Giữ status `in-review` cho phase 3–9 tới khi chạy các hàng VM trong `docs/test-matrix.md`.

## Câu hỏi mở
- Ai chạy các hàng VM (GNOME 42 / 46 / 51, KDE 6, Sway, Hyprland, Kubuntu .deb), và chạy khi nào? Code đã sẵn sàng, nhưng DoD của phase 3 / 6 / 7 / 8 cần các hàng này.
