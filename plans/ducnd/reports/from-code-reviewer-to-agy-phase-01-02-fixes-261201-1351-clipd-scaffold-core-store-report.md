# Review phase 1 + 2 (clipd): danh sách fix cho phiên agy

- Ngày: 2026-12-01. Review commit `d81a1a9` (feat(core)), base `98ef75f`.
- Plan: `plans/261201-1103-clipd-linux-clipboard-manager/` (phase-01, phase-02).
- Thang điểm theo rubric agy-cook: spec 4 / security 2 / quality 2 / tests 1 / maint 1. Còn issue High thì điểm tối đa 6.
- **Phiên agy:** fix theo thứ tự P2-01 → P1-01. Cuối phiên báo từng id là `fixed` hoặc `wontfix(lý do)`.

## Kết luận

**Điểm: 6/10, CHƯA PASS** (ngưỡng 9). Còn mở 2 High và 6 Medium.

| key | điểm | trừ vì |
|---|---|---|
| spec | 2.5/4 | P2-01 (High), P1-01 |
| security | 1/2 | P2-01, P2-03 |
| quality | 2/2 | none |
| tests | 0/1 | P2-02 (High), P2-06 |
| maint | 0.5/1 | P2-04, P2-05 |

Chấm riêng: phase 1 khoảng 8.5 (chỉ thiếu verify build/CI), phase 2 được 6.

Kết quả gate đã chạy lại: `cargo fmt --all -- --check` pass. `cargo clippy -p clipd-core --all-targets -- -D warnings` pass. `cargo test -p clipd-core` pass 15/15. `crates/clipd` chưa build lần nào vì host thiếu `libgtk-4-dev`.

Những phần làm tốt, không được làm hỏng khi fix: tách module rõ, có SPDX header, có error type chung, `write_atomic_0600` (ghi file tạm rồi rename), `remove_item_files` chặn path traversal, escape đúng cho FTS5 và LIKE, trigger không re-index FTS khi touch/pin (test audit trigger viết tốt), TTL xoá theo lô, chặn `user_version` mới hơn bản đang hỗ trợ.

## Bắt buộc fix (High/Medium)

### P2-01 · High · `delete()` để lại plaintext trong WAL
- File: `crates/clipd-core/src/store_writer.rs:161-185`.
- Vấn đề: `delete()` không checkpoint, trong khi spec phase 2 yêu cầu "xoá là xoá thật (không còn trong FTS/WAL)". Test hiện tại tự gọi `checkpoint_truncate()` nên lỗi này bị che.
- Bằng chứng (probe bản release): insert canary rồi `delete(id)`, canary **vẫn còn trong `clipd.db-wal`** (file WAL 78 KB). Canary chỉ mất sau khi gọi `checkpoint_truncate()`.
- Fix: trong `delete()`, nếu `deleted > 0` thì gọi `self.checkpoint_truncate()`, giống cách `clear_all` đang làm.
- Test: insert canary, gọi `delete` (KHÔNG checkpoint thủ công). Trong lúc writer còn mở, đọc raw bytes của `clipd.db` và `clipd.db-wal` và assert không chứa canary. Bỏ dòng `checkpoint_truncate()` thủ công trong `deleted_item_is_scrubbed_from_fts_shadow_tables`.

### P2-02 · High · Test FTS secure-delete luôn pass dù secure-delete tắt
- File: `crates/clipd-core/tests/security_test.rs:65-97`.
- Vấn đề: index trigram lưu term 3 ký tự, có nén prefix, nên chuỗi liền "topsecret" không bao giờ xuất hiện trong `items_fts_data`, kể cả khi KHÔNG bật secure-delete. Assertion hiện tại vì thế luôn pass.
- Bằng chứng: tắt secure-delete (`INSERT INTO items_fts(items_fts, rank) VALUES('secure-delete', 0)`) thì assertion hiện tại vẫn pass, nhưng 14/20 trigram của secret còn nằm trong shadow bytes. Khi bật thì còn 0/20.
- Fix test:
  1. Chọn secret có các ký tự đều khác nhau (vd `"qzxjkvwyb"`) để các trigram không share prefix và nằm nguyên vẹn trong leaf.
  2. Kiểm tra đối chứng: TRƯỚC khi delete, nối tất cả `block` lại phải tìm thấy ít nhất 1 trigram của secret (chứng minh cách dò có tác dụng).
  3. SAU khi delete: không còn trigram nào.
  4. Mutation check (không commit): tạm comment dòng `secure-delete` trong `schema.rs`, test phải FAIL. Revert lại rồi ghi kết quả vào summary.

### P2-03 · Medium · `checkpoint_truncate()` bỏ qua trạng thái busy
- File: `crates/clipd-core/src/store_writer.rs:220-226`.
- Vấn đề: `PRAGMA wal_checkpoint(TRUNCATE)` trả về một row `(busy, log, checkpointed)` nhưng `execute_batch` bỏ qua nó. Khi có reader đang giữ snapshot, checkpoint chờ hết busy_timeout 5s rồi trả busy=1, nhưng hàm vẫn trả `Ok` nên caller tưởng WAL đã được xoá sạch.
- Bằng chứng: giữ 1 read transaction, insert rồi delete canary, `clear_all()` trả `Ok(1)` sau 5.0s nhưng canary **vẫn còn trong -wal**.
- Fix: dùng `query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0))`, trả `Result<bool>` (true = đã scrub xong), nếu busy thì `warn!`. `delete`, `clear_all`, `purge_expired` giữ nguyên kiểu trả về, chỉ log. Thêm doc comment cho `StoreReader`: không giữ read transaction lâu, collect kết quả ngay như code hiện tại.
- Test: khi read transaction đang mở, `checkpoint_truncate()` trả `false`. Sau khi đóng transaction, hàm trả `true` và -wal không còn canary. Test mất khoảng 5s vì busy_timeout của writer, chấp nhận được.

### P2-04 · Medium · Index không khớp ORDER BY nên mỗi lần mở popup phải scan và sort toàn bảng
- File: `crates/clipd-core/src/schema.rs:30`. Các query liên quan: `store_reader.rs:28-52`, `search.rs:46-58`.
- Vấn đề: index `(pinned, last_used_at DESC)` không phục vụ được `ORDER BY pinned DESC, last_used_at DESC, id DESC`. EXPLAIN cho ra `USE TEMP B-TREE FOR RIGHT PART OF ORDER BY`.
- Bằng chứng (50k item): `list_recent(50)` mất **15.9 ms** (Rust release), với index mới còn **0.05 ms**. Query ngắn (P2-05) giảm từ 40.8 ms xuống 0.19 ms.
- Fix: schema v1 chưa phát hành (app chưa mở DB, máy dev chưa có `~/.local/share/clipd`) nên sửa thẳng `MIGRATION_V1`: `CREATE INDEX items_recent ON items(pinned, last_used_at, id);`. Quét ngược index khớp mọi ORDER BY DESC. Query TTL `pinned=0 AND last_used_at<?` và `list_pinned` vẫn dùng index này (đã kiểm bằng EXPLAIN). KHÔNG tăng `SCHEMA_VERSION`.
- Test: đưa SQL của list/search ra thành `const` trong module. Viết unit test `#[cfg(test)]` chạy `EXPLAIN QUERY PLAN` và assert:
  - `list_recent`, `list_pinned`: không có `TEMP B-TREE`.
  - query ngắn: có `USING INDEX items_recent` và không có `RIGHT PART OF ORDER BY`. Bước sort ngoài trên tối đa 500 dòng thì chấp nhận.
- Doc: cập nhật SQL trong `phase-02-core-store-and-settings.md`. Nếu chạy qua agy-cook (agy không được sửa plan dir) thì để phiên Claude chính sửa.

### P2-05 · Medium · Query ngắn (dưới 3 ký tự) không tìm được item pin cũ
- File: `crates/clipd-core/src/search.rs:52`.
- Vấn đề: subquery chỉ lấy 500 item theo `last_used_at`, nên item pin cũ hơn 500 item gần nhất không tìm được bằng query 1–2 ký tự. Pin là vĩnh viễn và luôn hiện đầu list, nên phải tìm được.
- Bằng chứng: với 50k item, item pin id=1 (`last_used_at` cũ nhất) không có trong kết quả `search_items("en")`.
- Fix: đổi subquery sang `ORDER BY pinned DESC, last_used_at DESC, id DESC LIMIT ?1` (dùng chung index của P2-04). Cập nhật doc comment của `search_items`.
- Test: tạo 1 item pin cũ và 600 item mới hơn. Query 2 ký tự có trong item pin phải trả về item đó.

### P2-06 · Medium · Bench chỉ đo needle hiếm, chưa đo worst case
- File: `crates/clipd-core/tests/search_test.rs:74-119`.
- Vấn đề: bench hiện tại chỉ đo các query có đúng 1 kết quả. Chưa đo `list_recent` ở 50k, query ngắn, và FTS rộng. FTS rộng (khớp mọi dòng) mất **37.9 ms @50k (release)**, sát ngân sách 50 ms.
- Fix: thêm 1 test `#[ignore]` để chạy bằng `cargo test -p clipd-core --release -- --ignored`. Test đo median 10 lần ở 50k item: `list_recent(50,0)` < 5 ms, query ngắn < 20 ms, FTS rộng < 50 ms. Đặt comment `// reason: release-only perf bench, timing không ổn định ở debug` ngay trên `#[ignore]`. Giữ nguyên bench debug hiện có. Ghi số đo vào summary.

### P1-01 · Medium · Phase 1 ghi "Done" nhưng `crates/clipd` chưa build lần nào
- File: bảng Phases trong `plan.md`; mục Success Criteria của `phase-01-scaffold-workspace.md`.
- Vấn đề: còn 2 tiêu chí chưa tick (build trên Ubuntu 22.04, CI xanh) nhưng plan ghi Done. Binary cùng gtk4 0.9.7/glib 0.20 chưa compile lần nào.
- Fix (chọn 1 trong 2):
  a. Verify trong container. Đây là 1 tác vụ nặng, target dir để ngoài repo:
     ```bash
     docker run --rm -v "$PWD":/src -w /src ubuntu:22.04 bash -c '
       apt-get update -qq && apt-get install -y -qq --no-install-recommends curl ca-certificates build-essential pkg-config libgtk-4-dev >/dev/null &&
       curl -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal -c clippy &&
       . "$HOME/.cargo/env" && export CARGO_TARGET_DIR=/tmp/t &&
       cargo clippy --workspace --all-targets -- -D warnings && cargo run -q -p clipd -- --version'
     ```
     Nếu pass: tick tiêu chí build và dán phần cuối log vào phase doc. Tiêu chí CI vẫn chờ push.
  b. Hoặc đổi status Phase 1 thành "In review — chờ verify build GTK/CI".
- Phase 2 cũng đổi về "In review" cho tới khi review lại đạt từ 9 điểm.

## Nên fix (Low, không chặn pass)
- **P2-07**: `security_test.rs` assert thêm `clipd.db-wal` và `clipd.db-shm` có mode 0600 khi writer còn mở. Spec ghi rõ "kể cả -wal/-shm".
- **P2-08**: `schema.rs:67-75` đọc `user_version` ở ngoài transaction. Nên dùng `transaction_with_behavior(TransactionBehavior::Immediate)` và đọc version bên trong, để 2 process không cùng migrate và lỗi giữa chừng được rollback rõ ràng.
- **P2-09**: `insert_text("")` tạo ra dòng rỗng (preview ""). Nên bỏ qua chuỗi rỗng ngay ở core để mọi backend dùng chung, thêm `InsertOutcome::SkippedEmpty`.
- **P2-10**: `paths.rs:31-46` đang nhận `XDG_*_HOME` là đường dẫn tương đối, trái spec XDG (phải bỏ qua). Thêm `.filter(|p| Path::new(p).is_absolute())`.
- **P2-11**: `enforce_db_permissions()` chạy ở mỗi lần insert (`store_writer.rs:72,139`), tốn 3 lần stat+chmod mà không cần, vì SQLite tạo -wal/-shm theo mode của file DB. Nên tạo file DB với mode 0600 trước `Connection::open`, rồi chỉ enforce lúc open và lúc checkpoint.
- **P2-12**: `store_writer.rs` dài 283 dòng, trộn logic DB với file media, và `ttl.rs` import `remove_item_files` từ writer. Nếu sau khi fix file vượt khoảng 300 dòng thì tách `media.rs` (`remove_item_files`, `sha256_bytes`, `hex_encode`, phần ghi ảnh/thumb).
- **P1-02**: `data/`, `extension/`, `packaging/` đang rỗng nên git không track, clone mới sẽ không có các thư mục này. Thêm `.gitkeep`, hoặc để tới phase dùng tới (YAGNI).

## Để cho phase sau (không làm ở đây)
- `umask(0o077)` khi app khởi động (architecture phase 2 giao việc này cho app): làm ở phase 3/4, khi app bắt đầu mở DB.
- Lịch TTL: purge lúc khởi động và mỗi 10 phút trên writer thread. Nếu `checkpoint_truncate()` trả `false` thì thử lại ở lần chạy sau.
- Helper chuyển `img_path`/`thumb_path` (đang là đường dẫn tương đối với `data_dir`) thành đường dẫn đầy đủ, làm khi UI cần (phase 4).

## Tiêu chí pass ở lần review sau
1. Fix hết P2-01…P2-06 và P1-01; summary báo từng id.
2. `cargo fmt --all -- --check`, `cargo clippy -p clipd-core --all-targets -- -D warnings`, `cargo test -p clipd-core` đều pass, mỗi lệnh chạy riêng.
3. `cargo test -p clipd-core --release -- --ignored` pass và có ghi số đo.
4. Đã làm mutation check của P2-02 (test FAIL khi tắt secure-delete) và đã revert.
5. Không file nào quá 400 dòng, không đổi `SCHEMA_VERSION`, không thêm dependency mới.
6. Status trong plan và các phase khớp với thực tế.

## Câu hỏi mở
> **Đã chốt (14:26):** xem `from-code-reviewer-to-agy-open-questions-decisions-261201-1426-clipd-fix-batch-report.md` (D1, D2). agy làm theo, không chờ hỏi.

- Config TOML có giá trị sai (vd `ttl = "2h"`): trả lỗi cứng (`Err`, như hiện tại) hay dùng default kèm warn để daemon vẫn chạy? Quyết ở phase app.
- P2-05 ưu tiên item pin trong query ngắn, lệch nhẹ so với chữ "500 item gần nhất" trong spec. Nếu có hơn 500 item pin thì query ngắn chỉ quét pin. MVP chấp nhận được không?
