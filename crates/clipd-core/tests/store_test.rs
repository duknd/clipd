// SPDX-License-Identifier: GPL-3.0-or-later

use clipd_core::limits::{MAX_IMAGE_BYTES, MAX_IMAGE_WIDTH, MAX_TEXT_BYTES};
use clipd_core::{
    purge_expired, AppPaths, Config, InsertOutcome, ItemKind, NewImageItem, PasteKey, StoreReader,
    StoreWriter, Theme, TtlSetting,
};
use tempfile::TempDir;

fn setup() -> (TempDir, AppPaths, StoreWriter, StoreReader) {
    let tmp = TempDir::new().expect("tempdir");
    let paths = AppPaths::from_roots(&tmp.path().join("data"), &tmp.path().join("config"));
    let writer = StoreWriter::open(&paths).expect("open writer");
    let reader = StoreReader::open(&paths).expect("open reader");
    (tmp, paths, writer, reader)
}

#[test]
fn dedup_bumps_last_used_at_without_creating_duplicate() {
    let (_tmp, _paths, mut writer, reader) = setup();

    let first = writer
        .insert_text("text/plain", "hello world", 100)
        .expect("insert 1");
    let id = match first {
        InsertOutcome::Inserted(id) => id,
        other => panic!("expected Inserted, got {other:?}"),
    };

    writer
        .insert_text("text/plain", "second item", 150)
        .expect("insert 2");

    let dup = writer
        .insert_text("text/plain", "hello world", 200)
        .expect("insert dup");
    assert_eq!(dup, InsertOutcome::Bumped(id));
    assert_eq!(reader.count().expect("count"), 2);

    let recent = reader.list_recent(10, 0).expect("list");
    assert_eq!(recent[0].id, id);
    assert_eq!(recent[0].last_used_at, 200);
}

#[test]
fn pagination_returns_preview_and_lazy_loads_full() {
    let (_tmp, _paths, mut writer, reader) = setup();

    let long_text = "x".repeat(500);
    let InsertOutcome::Inserted(id1) = writer
        .insert_text("text/plain", &long_text, 100)
        .expect("insert 1")
    else {
        panic!("expected Inserted");
    };
    writer
        .insert_text("text/plain", "item 2", 200)
        .expect("insert 2");
    writer
        .insert_text("text/plain", "item 3", 300)
        .expect("insert 3");

    let page1 = reader.list_recent(2, 0).expect("page1");
    assert_eq!(page1.len(), 2);
    assert_eq!(page1[0].preview, "item 3");
    assert_eq!(page1[1].preview, "item 2");

    let page2 = reader.list_recent(2, 2).expect("page2");
    assert_eq!(page2.len(), 1);
    assert_eq!(page2[0].id, id1);
    assert_eq!(page2[0].preview.chars().count(), 200);

    let detail = reader.load_full(id1).expect("load_full").expect("some");
    assert_eq!(detail.text.as_deref(), Some(long_text.as_str()));
}

#[test]
fn pin_persists_across_clear_all_and_ttl() {
    let (_tmp, _paths, mut writer, reader) = setup();

    let InsertOutcome::Inserted(pinned_id) = writer
        .insert_text("text/plain", "keep me", 10)
        .expect("insert pinned")
    else {
        panic!("expected Inserted");
    };
    writer.set_pinned(pinned_id, true).expect("pin");
    writer
        .insert_text("text/plain", "drop me", 20)
        .expect("insert unpinned");

    let cleared = writer.clear_all().expect("clear_all");
    assert_eq!(cleared, 1);
    assert_eq!(reader.count().expect("count"), 1);
    assert_eq!(reader.list_pinned(10, 0).expect("pinned")[0].id, pinned_id);

    // TTL purge also keeps pinned items
    let purged = purge_expired(&mut writer, TtlSetting::OneHour, 100_000).expect("purge");
    assert_eq!(purged, 0);
    assert_eq!(reader.count().expect("count after purge"), 1);
}

#[test]
fn ttl_purges_in_batches_and_deletes_image_files() {
    let (_tmp, paths, mut writer, reader) = setup();

    // Insert 620 expired items (> TTL_BATCH_SIZE 500) + 1 fresh item
    for i in 0..620 {
        writer
            .insert_text("text/plain", &format!("expired-{i}"), 1_000 + i)
            .expect("insert expired");
    }

    let img_bytes = b"fake-png-bytes";
    let thumb_bytes = b"fake-thumb-bytes";
    let InsertOutcome::Inserted(img_id) = writer
        .insert_image(
            &NewImageItem {
                mime: "image/png",
                png_bytes: img_bytes,
                thumb_bytes,
                width: 800,
                height: 600,
            },
            1_000,
        )
        .expect("insert img")
    else {
        panic!("expected Inserted");
    };

    let detail = reader.load_full(img_id).expect("load img").expect("some");
    assert_eq!(detail.summary.kind, ItemKind::Image);
    assert_eq!(detail.summary.preview, "Image 800×600");
    let img_rel = detail.img_path.as_ref().expect("img_path");
    let thumb_rel = detail.summary.thumb_path.as_ref().expect("thumb_path");
    assert!(paths.data_dir.join(img_rel).exists());
    assert!(paths.data_dir.join(thumb_rel).exists());

    writer
        .insert_text("text/plain", "fresh", 10_000)
        .expect("insert fresh");

    // Off does nothing
    assert_eq!(
        purge_expired(&mut writer, TtlSetting::Off, 10_000).expect("off"),
        0
    );

    let purged = purge_expired(&mut writer, TtlSetting::OneHour, 10_000).expect("purge");
    assert_eq!(purged, 621);
    assert_eq!(reader.count().expect("remaining"), 1);
    assert!(!paths.data_dir.join(img_rel).exists());
    assert!(!paths.data_dir.join(thumb_rel).exists());
}

#[test]
fn enforces_per_item_limits() {
    let (_tmp, _paths, mut writer, reader) = setup();

    let huge_text = "a".repeat(MAX_TEXT_BYTES + 1);
    assert_eq!(
        writer
            .insert_text("text/plain", &huge_text, 100)
            .expect("huge text"),
        InsertOutcome::SkippedTooLarge
    );

    let huge_img = vec![0u8; MAX_IMAGE_BYTES + 1];
    assert_eq!(
        writer
            .insert_image(
                &NewImageItem {
                    mime: "image/png",
                    png_bytes: &huge_img,
                    thumb_bytes: b"",
                    width: 100,
                    height: 100,
                },
                100
            )
            .expect("huge img"),
        InsertOutcome::SkippedTooLarge
    );

    assert_eq!(
        writer
            .insert_image(
                &NewImageItem {
                    mime: "image/png",
                    png_bytes: b"small",
                    thumb_bytes: b"",
                    width: MAX_IMAGE_WIDTH + 1,
                    height: 100,
                },
                100
            )
            .expect("wide img"),
        InsertOutcome::SkippedTooLarge
    );

    assert_eq!(reader.count().expect("count"), 0);
}

#[test]
fn schema_migration_is_idempotent_and_config_roundtrips() {
    let (_tmp, paths, mut writer, _reader) = setup();
    writer
        .insert_text("text/plain", "persist", 100)
        .expect("insert");
    drop(writer);

    // Re-opening must not fail or wipe data
    let writer2 = StoreWriter::open(&paths).expect("reopen writer");
    drop(writer2);
    let reader2 = StoreReader::open(&paths).expect("reopen reader");
    assert_eq!(reader2.count().expect("count"), 1);

    let default_cfg = Config::load_or_default(&paths.config_path).expect("default cfg");
    assert_eq!(default_cfg, Config::default());

    let custom_cfg = Config {
        ttl: TtlSetting::SevenDays,
        paste_key: PasteKey::CtrlShiftV,
        terminal_apps: vec!["Alacritty".into()],
        theme: Theme::Dark,
    };
    custom_cfg.save(&paths).expect("save cfg");
    let loaded = Config::load_or_default(&paths.config_path).expect("load cfg");
    assert_eq!(loaded, custom_cfg);
}

#[test]
fn skips_empty_text_and_handles_checkpoint_busy_contention() {
    let (_tmp, paths, mut writer, _reader) = setup();

    assert_eq!(
        writer
            .insert_text("text/plain", "", 100)
            .expect("empty text"),
        InsertOutcome::SkippedEmpty
    );

    let canary = "busy_checkpoint_canary_xyz";
    let InsertOutcome::Inserted(id) = writer
        .insert_text("text/plain", canary, 100)
        .expect("insert canary")
    else {
        panic!("expected Inserted");
    };

    // Hold an open read transaction on a second connection to force checkpoint busy=1
    let reader_conn = rusqlite::Connection::open(&paths.db_path).expect("open blocking reader");
    reader_conn.execute_batch("BEGIN;").expect("begin read tx");
    let _: i64 = reader_conn
        .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
        .expect("read count");

    assert!(writer.delete(id).expect("delete while reader busy"));
    assert!(
        !writer.checkpoint_truncate().expect("busy checkpoint"),
        "expected checkpoint_truncate to return false while read tx is open"
    );

    reader_conn.execute_batch("COMMIT;").expect("end read tx");
    assert!(
        writer.checkpoint_truncate().expect("clear checkpoint"),
        "expected checkpoint_truncate to succeed after read tx closes"
    );

    let wal_path = paths.data_dir.join("clipd.db-wal");
    if wal_path.exists() {
        let wal_bytes = std::fs::read(&wal_path).expect("read wal");
        assert!(
            !wal_bytes
                .windows(canary.len())
                .any(|w| w == canary.as_bytes()),
            "canary still present in -wal after successful checkpoint"
        );
    }
}
