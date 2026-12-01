// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use clipd_core::{search_items, AppPaths, StoreReader, StoreWriter};
use tempfile::TempDir;

fn setup() -> (TempDir, StoreWriter, StoreReader) {
    let tmp = TempDir::new().expect("tempdir");
    let paths = AppPaths::from_roots(&tmp.path().join("data"), &tmp.path().join("config"));
    let writer = StoreWriter::open(&paths).expect("open writer");
    let reader = StoreReader::open(&paths).expect("open reader");
    (tmp, writer, reader)
}

#[test]
fn searches_vietnamese_without_accents_and_url_substrings() {
    let (_tmp, mut writer, reader) = setup();

    writer
        .insert_text("text/plain", "Đường Nguyễn Huệ, Quận 1", 100)
        .expect("insert 1");
    writer
        .insert_text("text/plain", "Hỗ trợ Tiếng Việt có dấu đầy đủ", 200)
        .expect("insert 2");
    writer
        .insert_text(
            "text/plain",
            "https://example.com/api/v2/items?token=secret_123",
            300,
        )
        .expect("insert 3");

    let res_duong = search_items(&reader, "duong", 10, 0).expect("search duong");
    assert_eq!(res_duong.len(), 1);
    assert!(res_duong[0].preview.contains("Đường"));

    let res_tv = search_items(&reader, "tieng viet", 10, 0).expect("search tieng viet");
    assert_eq!(res_tv.len(), 1);
    assert!(res_tv[0].preview.contains("Tiếng Việt"));

    let res_url = search_items(&reader, "v2/items", 10, 0).expect("search url");
    assert_eq!(res_url.len(), 1);
    assert!(res_url[0].preview.contains("example.com"));
}

#[test]
fn short_queries_and_special_characters_work_safely() {
    let (_tmp, mut writer, reader) = setup();

    writer
        .insert_text("text/plain", "Đi học", 100)
        .expect("insert 1");
    writer
        .insert_text("text/plain", "100% _test_ \"quoted\" OR AND *", 200)
        .expect("insert 2");

    // Query < 3 chars uses LIKE on folded column
    let res_short = search_items(&reader, "đi", 10, 0).expect("short query");
    assert_eq!(res_short.len(), 1);
    assert_eq!(res_short[0].preview, "Đi học");

    // Special FTS5 / LIKE characters must not cause syntax errors
    let res_quote = search_items(&reader, "\"quoted\" OR", 10, 0).expect("fts special");
    assert_eq!(res_quote.len(), 1);

    let res_pct = search_items(&reader, "%", 10, 0).expect("like special %");
    assert_eq!(res_pct.len(), 1);

    let res_under = search_items(&reader, "_", 10, 0).expect("like special _");
    assert_eq!(res_under.len(), 1);
}

#[test]
fn short_query_finds_old_pinned_item_beyond_recent_500() {
    let (_tmp, mut writer, reader) = setup();

    let clipd_core::InsertOutcome::Inserted(pin_id) = writer
        .insert_text("text/plain", "zv pinned ancient entry", 1)
        .expect("insert pinned")
    else {
        panic!("expected Inserted");
    };
    writer.set_pinned(pin_id, true).expect("pin");

    for i in 0..600 {
        writer
            .insert_text("text/plain", &format!("newer entry number {i}"), 100 + i)
            .expect("insert newer");
    }

    let hits = search_items(&reader, "zv", 20, 0).expect("short query for pinned");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, pin_id);
}

#[test]
fn benchmark_search_10k_and_50k_items_within_latency_budget() {
    let (_tmp, mut writer, reader) = setup();

    for i in 0..10_000 {
        let text = if i == 5_432 {
            "Đường Lê Lợi tìm kiếm nhanh 10k".to_string()
        } else {
            format!("clipboard history entry number {i} with sample payload")
        };
        writer
            .insert_text("text/plain", &text, 1_000 + i as i64)
            .expect("insert 10k");
    }

    let start_10k = Instant::now();
    let hits_10k = search_items(&reader, "duong le loi", 50, 0).expect("search 10k");
    let elapsed_10k = start_10k.elapsed();
    assert_eq!(hits_10k.len(), 1);
    assert!(
        elapsed_10k.as_millis() < 20,
        "10k search took {}ms (budget < 20ms)",
        elapsed_10k.as_millis()
    );

    for i in 10_000..50_000 {
        let text = if i == 42_000 {
            "https://internal.service.local/v2/needle/endpoint".to_string()
        } else {
            format!("extra clipboard payload row {i} for 50k benchmark")
        };
        writer
            .insert_text("text/plain", &text, 1_000 + i as i64)
            .expect("insert 50k");
    }

    let start_50k = Instant::now();
    let hits_50k = search_items(&reader, "needle/endpoint", 50, 0).expect("search 50k");
    let elapsed_50k = start_50k.elapsed();
    assert_eq!(hits_50k.len(), 1);
    assert!(
        elapsed_50k.as_millis() < 50,
        "50k search took {}ms (budget < 50ms)",
        elapsed_50k.as_millis()
    );
}

// reason: release-only perf bench, timing không ổn định ở debug
#[test]
#[ignore]
fn benchmark_50k_worst_case_release() {
    let (_tmp, mut writer, reader) = setup();

    for i in 0..50_000 {
        writer
            .insert_text(
                "text/plain",
                &format!("clipboard history entry number {i} sample payload"),
                1_000 + i as i64,
            )
            .expect("insert 50k");
    }

    let median_ms = |mut f: Box<dyn FnMut()>| -> f64 {
        let mut samples = Vec::with_capacity(10);
        for _ in 0..10 {
            let t = Instant::now();
            f();
            samples.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        samples.sort_by(|a, b| a.total_cmp(b));
        (samples[4] + samples[5]) / 2.0
    };

    let list_ms = median_ms(Box::new(|| {
        let res = reader.list_recent(50, 0).expect("list_recent");
        assert_eq!(res.len(), 50);
    }));
    let short_ms = median_ms(Box::new(|| {
        let res = search_items(&reader, "en", 50, 0).expect("short query");
        assert_eq!(res.len(), 50);
    }));
    let broad_fts_ms = median_ms(Box::new(|| {
        let res = search_items(&reader, "clipboard", 50, 0).expect("broad fts");
        assert_eq!(res.len(), 50);
    }));

    println!(
        "50k release medians: list_recent={list_ms:.2}ms, short_query={short_ms:.2}ms, broad_fts={broad_fts_ms:.2}ms"
    );
    assert!(list_ms < 5.0, "list_recent median {list_ms:.2}ms >= 5ms");
    assert!(
        short_ms < 20.0,
        "short_query median {short_ms:.2}ms >= 20ms"
    );
    assert!(
        broad_fts_ms < 50.0,
        "broad_fts median {broad_fts_ms:.2}ms >= 50ms"
    );
}
