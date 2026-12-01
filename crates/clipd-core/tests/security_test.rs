// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use clipd_core::{AppPaths, Config, InsertOutcome, NewImageItem, StoreWriter};
use rusqlite::Connection;
use tempfile::TempDir;

#[cfg(unix)]
fn mode_of(path: &std::path::Path) -> u32 {
    std::fs::metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}

#[test]
fn directories_are_0700_and_files_are_0600() {
    let tmp = TempDir::new().expect("tempdir");
    let paths = AppPaths::from_roots(&tmp.path().join("data"), &tmp.path().join("config"));
    let mut writer = StoreWriter::open(&paths).expect("open writer");

    writer
        .insert_image(
            &NewImageItem {
                mime: "image/png",
                png_bytes: b"secret-png-payload",
                thumb_bytes: b"secret-thumb-payload",
                width: 64,
                height: 64,
            },
            100,
        )
        .expect("insert image");

    Config::default().save(&paths).expect("save config");

    #[cfg(unix)]
    {
        for dir in [
            &paths.data_dir,
            &paths.img_dir,
            &paths.thumb_dir,
            &paths.config_dir,
        ] {
            assert_eq!(mode_of(dir), 0o700, "dir {}", dir.display());
        }

        assert_eq!(mode_of(&paths.db_path), 0o600, "db_path");
        assert_eq!(mode_of(&paths.config_path), 0o600, "config_path");

        let wal_path = paths.data_dir.join("clipd.db-wal");
        let shm_path = paths.data_dir.join("clipd.db-shm");
        assert!(wal_path.exists(), "wal should exist while writer is open");
        assert!(shm_path.exists(), "shm should exist while writer is open");
        assert_eq!(mode_of(&wal_path), 0o600, "db-wal");
        assert_eq!(mode_of(&shm_path), 0o600, "db-shm");

        for entry in std::fs::read_dir(&paths.img_dir).expect("read img_dir") {
            let entry = entry.expect("entry");
            assert_eq!(mode_of(&entry.path()), 0o600, "img file");
        }
        for entry in std::fs::read_dir(&paths.thumb_dir).expect("read thumb_dir") {
            let entry = entry.expect("entry");
            assert_eq!(mode_of(&entry.path()), 0o600, "thumb file");
        }
    }
}

#[test]
fn deleted_item_is_scrubbed_from_fts_shadow_tables_and_wal() {
    let tmp = TempDir::new().expect("tempdir");
    let paths = AppPaths::from_roots(&tmp.path().join("data"), &tmp.path().join("config"));
    let mut writer = StoreWriter::open(&paths).expect("open writer");

    // Distinct characters so trigrams do not share prefixes in FTS5 leaves.
    let secret = "qzxjkvwyb";
    let InsertOutcome::Inserted(id) = writer
        .insert_text("text/plain", secret, 100)
        .expect("insert secret")
    else {
        panic!("expected Inserted");
    };

    // Baseline check: trigrams are present in FTS5 shadow blocks before delete.
    let read_fts_bytes = || -> Vec<u8> {
        let conn = Connection::open(&paths.db_path).expect("open raw");
        let mut stmt = conn
            .prepare("SELECT block FROM items_fts_data")
            .expect("prepare shadow query");
        let blocks = stmt
            .query_map([], |row| row.get::<_, Vec<u8>>(0))
            .expect("query blocks");
        let mut all = Vec::new();
        for b in blocks {
            all.extend_from_slice(&b.expect("block bytes"));
        }
        all
    };

    let before_bytes = read_fts_bytes();
    let trigrams = ["qzx", "zxj", "xjk", "jkv", "kvw", "vwy", "wyb"];
    assert!(
        trigrams
            .iter()
            .any(|t| before_bytes.windows(3).any(|w| w == t.as_bytes())),
        "expected at least one trigram in items_fts_data before delete"
    );

    // Delete WITHOUT calling checkpoint_truncate() manually (P2-01).
    assert!(writer.delete(id).expect("delete"));

    // While writer is still open, neither db nor -wal may contain the secret.
    let db_bytes = std::fs::read(&paths.db_path).expect("read db");
    assert!(
        !db_bytes
            .windows(secret.len())
            .any(|w| w == secret.as_bytes()),
        "deleted secret leaked in clipd.db"
    );
    let wal_path = paths.data_dir.join("clipd.db-wal");
    if wal_path.exists() {
        let wal_bytes = std::fs::read(&wal_path).expect("read wal");
        assert!(
            !wal_bytes
                .windows(secret.len())
                .any(|w| w == secret.as_bytes()),
            "deleted secret leaked in clipd.db-wal"
        );
    }

    drop(writer);

    let after_bytes = read_fts_bytes();
    for t in trigrams {
        assert!(
            !after_bytes.windows(3).any(|w| w == t.as_bytes()),
            "deleted trigram '{t}' leaked in items_fts_data shadow table"
        );
    }
}

#[test]
fn touch_and_pin_do_not_reindex_fts() {
    let tmp = TempDir::new().expect("tempdir");
    let paths = AppPaths::from_roots(&tmp.path().join("data"), &tmp.path().join("config"));
    let mut writer = StoreWriter::open(&paths).expect("open writer");

    let InsertOutcome::Inserted(id) = writer
        .insert_text("text/plain", "stable fts index content", 100)
        .expect("insert")
    else {
        panic!("expected Inserted");
    };
    drop(writer);

    let raw = Connection::open(&paths.db_path).expect("open raw");
    raw.execute_batch(
        "CREATE TABLE fts_audit(evt TEXT);
         CREATE TRIGGER audit_fts_upd AFTER UPDATE ON items_fts_data BEGIN
             INSERT INTO fts_audit VALUES('upd');
         END;
         CREATE TRIGGER audit_fts_ins AFTER INSERT ON items_fts_data BEGIN
             INSERT INTO fts_audit VALUES('ins');
         END;
         CREATE TRIGGER audit_fts_del AFTER DELETE ON items_fts_data BEGIN
             INSERT INTO fts_audit VALUES('del');
         END;",
    )
    .expect("create audit triggers");
    drop(raw);

    let mut writer = StoreWriter::open(&paths).expect("reopen writer");
    writer.touch(id, 200).expect("touch");
    writer.set_pinned(id, true).expect("pin");
    writer.set_pinned(id, false).expect("unpin");
    drop(writer);

    let raw = Connection::open(&paths.db_path).expect("open raw 2");
    let count: i64 = raw
        .query_row("SELECT COUNT(*) FROM fts_audit", [], |row| row.get(0))
        .expect("audit count");
    assert_eq!(count, 0, "touch/pin must not trigger FTS re-indexing");
}
