# Chốt câu hỏi mở + thứ tự làm 1 lượt (clipd)

- Ngày: 2026-12-01 14:26. Anh đã giao quyền chốt: **agy làm theo các quyết định dưới đây, không dừng lại hỏi**.
- Đi kèm 2 file fix (vẫn còn hiệu lực):
  - `from-code-reviewer-to-agy-phase-01-02-fixes-261201-1351-clipd-scaffold-core-store-report.md`
  - `from-code-reviewer-to-agy-phase-03-09-fixes-261201-1408-clipd-backends-ui-packaging-report.md`
- Mục có nhãn **[đổi spec]** là quyết định lệch so với plan. Ghi lại lý do vào summary để Anh xem lại.

## Quyết định

### D1 · Config TOML có giá trị sai: daemon vẫn chạy
- `AppRuntime::init` (`crates/clipd/src/app.rs`): nếu `Config::load_or_default` lỗi thì `warn!`, gửi notification "config.toml lỗi, đang dùng cấu hình mặc định", rồi dùng `Config::default()`.
- **Không ghi đè** file của user. Nếu sau đó user đổi trong popover settings thì ghi file là chấp nhận được.
- Test: tách hàm `load_config_lenient(path) -> (Config, Option<String>)` và unit test với file `ttl = "2h"`, kết quả là default kèm thông báo lỗi.

### D2 · Query ngắn ưu tiên item pin: giữ như agy đã làm
- Subquery `ORDER BY pinned DESC, last_used_at DESC, id DESC LIMIT 500` giữ nguyên.
- Trường hợp hơn 500 item pin: chấp nhận cho MVP.

### D3 · Phím Delete (UI-01): chỉnh lại phần agy đang làm
- Delete chỉ xoá item khi ô search **trống**. Shift+Delete luôn xoá item. Các trường hợp khác trả `Propagation::Proceed` để entry xử lý.
- **Bỏ điều kiện "con trỏ ở cuối"** ở `popup.rs:305-311`: khi đang gõ thì con trỏ luôn ở cuối, nên điều kiện đó vẫn xoá nhầm.
- Test: tách hàm thuần `fn should_delete_item(search_empty: bool, shift: bool) -> bool` và unit test đủ 4 trường hợp.
- Docs: thêm dòng phím tắt vào README.

### D4 · gtk4-layer-shell (PK-03): 2 gói .deb, dùng gói có sẵn của distro [đổi spec]
Không tự build rồi đóng kèm `.so` + rpath như spec, vì mọi distro cần layer-shell đều đã có gói sẵn.
- **`jammy`** (Ubuntu 22.04/24.04, GNOME/X11 đầy đủ): không có layer-shell, build trên runner `ubuntu-22.04` như hiện tại.
- **`layershell`** (Ubuntu/Kubuntu 24.10+; Kubuntu có Plasma 6 đều ≥ 24.10): build trong **container `ubuntu:26.04`** với `--features layer-shell`, `Depends: libgtk4-layer-shell0`.
  - ⚠️ Job `build-deb-noble-layer-shell` hiện tại chạy trên runner 24.04 và cài `libgtk4-layer-shell-dev`: **noble không có gói này, job sẽ fail**. Phải chuyển sang container.
- **Kiểm tra thứ tự link thật:** từ `readelf -d target/release/clipd` lấy số dòng NEEDED của `libgtk4-layer-shell` và của `libwayland-client`. Layer-shell phải đứng trước, sai thì `exit 1`. `grep` như hiện tại không kiểm thứ tự.
- **RPM:** build trong container `fedora:latest` (`gtk4-devel gtk4-layer-shell-devel`), vì runner 24.04 cũng không có gói này.
- **AUR:** `depends=(... gtk4-layer-shell)`, build `--features layer-shell`.
- **Tarball:** build không có layer-shell (portable).
- `docs/install.md`: thêm bảng distro nào dùng gói nào.
- Ghi quyết định này vào phase-08. Nếu chạy qua agy-cook (agy không được sửa plan dir) thì để phiên Claude chính cập nhật.

### D5 · Có cả text lẫn ảnh thì ưu tiên text [đổi spec]
- Nguồn offer cả text và `image/png` thì lưu **text**; chỉ có ảnh thì lưu ảnh.
- Lý do: LibreOffice Calc (và một số editor) offer kèm ảnh render nên bị lưu nhầm thành ảnh. "Copy image" trong browser và tool screenshot không offer `text/plain`, nên vẫn lưu ảnh đúng.
- **DRY:** gom policy vào 1 hàm dùng chung trong `crates/clipd/src/backend/mod.rs`, ví dụ `fn choose_format(has_text: bool, has_png: bool) -> Option<ClipFormat>`. Ba chỗ chọn mime gọi hàm này và map ra mime/atom của mình:
  - `x11/watch.rs` `pick_preferred_target`
  - `datactl/watch.rs` `OfferCollector::pick_preferred`
  - `gnome/proxy.rs` `pick_gnome_mime`
- Test: unit test `choose_format` (text+png → text; chỉ png → image; chỉ text → text; không có gì → None). Sửa test `prefers_png_over_utf8_mime` cho đúng policy mới.

### D6 · KDE: portal là đường chính, hoãn spike fake-input
- Giữ phần sửa portal (DC-02). Không thêm code fake-input.
- Ghi vào phase-07 (DC-05): "Spike KWin fake-input: hoãn, cần VM KDE Plasma 6. Đường chính hiện tại là portal RemoteDesktop + fallback notification."

## Thứ tự làm (1 lượt)
1. Xong file fix phase 1–2 (P2-01…P2-06, P1-01).
2. Critical/High phase 3–9: X11-01, DC-01, DC-02, UI-01 (theo D3), PK-01, PK-02, PK-03 (theo D4), ALL-01, ALL-02/QA-01.
3. Medium phase 3–9, rồi tới D1 và D5.
4. Low: tuỳ, làm nếu còn thời gian.
5. Gate trong container Ubuntu 22.04 (phụ lục A file phase 3–9). Mỗi lệnh 1 tác vụ nặng:
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets --locked -- -D warnings`
   - `cargo test --workspace --locked`
   - `cargo test -p clipd-core --release -- --ignored`
   - `dbus-run-session -- bash scripts/e2e-x11.sh`
6. Commit theo nhóm (conventional commits, không nhắc AI), ví dụ:
   - `fix(core): ...`
   - `fix(x11): ...`
   - `fix(wayland): ...`
   - `fix(ui): ...`
   - `fix(packaging): ...`
   - `ci: ...`
7. **Không** tự đổi status thành `done`. Để status `in-review` và báo Claude review lại.

## Summary cuối phiên agy (bắt buộc)
- Báo từng id của cả 2 file fix và D1–D6: `fixed`, hoặc `wontfix(lý do)`.
- Dán phần cuối log của từng gate ở bước 5.
- Ghi số đo bench release (P2-06).
