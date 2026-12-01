---
phase: 2
title: "Core store and settings"
status: done
priority: P1
effort: "3d"
dependencies: [1]
---

# Phase 2: Core store and settings
<!-- Updated: Validation Session 1 - license/app id/GNOME 42+/KDE paste -->
<!-- Updated: Red Team Session 1 - writer/reader split, thumbnail lúc insert, trigram trên cột folded (đ→d), giới hạn mỗi mục, quyền file 0600, secure-delete, purge lúc khởi động -->

## Overview
`clipd-core`: model ClipItem, SQLite store + FTS5, dedup, pin, TTL, config TOML, đường dẫn XDG, quyền file, giới hạn mỗi mục. Unit test đầy đủ.

## Requirements
- Functional:
  - Thêm item text/ảnh; trùng sha256 → cập nhật `last_used_at` (bump), không tạo bản mới.
  - List mới nhất trước, **phân trang** (`LIMIT/OFFSET` hoặc keyset theo `last_used_at`), trả về **metadata + preview** (không trả full text/ảnh); `load_full(id)` lấy nội dung đầy đủ khi chọn.
  - Search không dấu, **substring** (FTS5 `trigram` trên cột `folded`); query < 3 ký tự → `LIKE` trên `folded` của 500 item gần nhất.
  - Pin/unpin, delete, clear all (giữ pinned).
  - TTL: xoá item chưa pin có `last_used_at < now - ttl`, **theo lô 500**, xoá file ảnh + thumbnail; chạy **ngay khi khởi động** rồi mỗi 10 phút.
  - Config: `ttl` = off|1h|12h|24h|7d (default 24h), `paste_key` = ctrl-v|ctrl-shift-v|shift-insert, `terminal_apps`, `theme`.
  - **Giới hạn mỗi mục** (số mục vẫn không giới hạn): text ≤ 10 MiB, ảnh ≤ 32 MiB (bytes PNG) và ≤ 16384×16384 px; vượt → bỏ qua + log.
- Non-functional: search 10k item < 20ms, 50k item < 50ms; dữ liệu chỉ user đọc được; xoá là xoá thật (không còn trong FTS/WAL).

## Architecture
```sql
CREATE TABLE items(
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL,            -- 'text' | 'image'
  mime TEXT NOT NULL,
  hash BLOB NOT NULL UNIQUE,     -- sha256(content)
  text TEXT,                     -- full text (kind=text)
  folded TEXT,                   -- fold(text): lowercase + bỏ dấu (NFD strip Mn) + đ→d
  preview TEXT NOT NULL,         -- 200 ký tự đầu / "Image 1920×1080"
  img_path TEXT, thumb_path TEXT,-- img/<hex>.png, thumb/<hex>.png (256px, tạo lúc insert)
  width INTEGER, height INTEGER,
  pinned INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, last_used_at INTEGER NOT NULL);
CREATE INDEX items_recent ON items(pinned, last_used_at, id);
CREATE VIRTUAL TABLE items_fts USING fts5(folded, content='items', content_rowid='id', tokenize='trigram');
INSERT INTO items_fts(items_fts, rank) VALUES('secure-delete', 1);
-- triggers: AFTER INSERT, AFTER DELETE, AFTER UPDATE OF folded (KHÔNG re-index khi touch/pin)
PRAGMA journal_mode=WAL; PRAGMA secure_delete=ON; PRAGMA user_version=1;
```
- Query cũng đi qua `fold()` → gõ "duong" ra "đường".
- **Threading (dùng ở app):** `StoreWriter` sở hữu connection ghi, chạy trên thread riêng, nhận lệnh qua channel (insert/touch/pin/delete/clear/purge); `StoreReader` mở connection read-only (WAL cho đọc song song) dùng cho list/search/load_full. Core chỉ cung cấp 2 kiểu này, sync.
- Ảnh: core nhận bytes PNG đã kiểm tra kích thước (app đọc IHDR trước khi decode) + bytes thumbnail; core hash + ghi atomic (tmp + rename).
- Paths: DB `$XDG_DATA_HOME/clipd/clipd.db`, `img/`, `thumb/`; config `$XDG_CONFIG_HOME/clipd/config.toml` (D1: nếu `config.toml` sai định dạng thì dùng mặc định và thông báo, không ghi đè file). Thư mục tạo 0700, file 0600 (kể cả `-wal`/`-shm`; app đặt `umask(0o077)` lúc khởi động).
- Sau purge/clear all: `PRAGMA wal_checkpoint(TRUNCATE)`.

## Related Code Files
- Create: `crates/clipd-core/src/{item.rs,store_writer.rs,store_reader.rs,schema.rs,search.rs,fold.rs,ttl.rs,config.rs,paths.rs,limits.rs,error.rs}`, `crates/clipd-core/tests/{store_test.rs,search_test.rs,security_test.rs}`

## Implementation Steps
1. `paths.rs` (XDG + tạo dir 0700), `limits.rs` (hằng số giới hạn).
2. `schema.rs`: migration theo `user_version`, tokenizer trigram + secure-delete ngay v1.
3. `fold.rs` + test tiếng Việt (đ/Đ, dấu thanh, tổ hợp).
4. `store_writer.rs` / `store_reader.rs` theo API ở trên.
5. `search.rs`: trigram ≥ 3 ký tự, LIKE cho query ngắn, escape input.
6. `ttl.rs`: purge theo lô + xoá file + checkpoint.
7. `config.rs`: serde TOML, default, ghi atomic 0600.
8. Tests dùng `tempfile` (không đụng `~/.local/share`).

## Success Criteria
- [x] Test: dedup bump; pin giữ khi clear/TTL; TTL xoá ảnh + thumb; search "duong"/"tieng viet"/substring giữa URL; migration idempotent
- [x] Test bảo mật: file mode 0600/0700; sau delete, nội dung không còn trong `items_fts_*` shadow tables
- [x] `touch`/`pin` không làm FTS re-index (đo bằng test đếm thay đổi)
- [x] Bench: 10k item search < 20ms, 50k < 50ms
- [x] `cargo test -p clipd-core` xanh

## Risk Assessment
- Trigram index lớn hơn (~3× text) → chấp nhận; text đã giới hạn 10 MiB/mục.
- FTS5 secure-delete cần SQLite ≥ 3.42 → bundled đáp ứng (test xác nhận).
