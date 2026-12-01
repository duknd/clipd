// SPDX-License-Identifier: GPL-3.0-or-later

//! Accent-insensitive substring search via FTS5 trigram and short-query LIKE fallback.

use rusqlite::params;

use crate::error::Result;
use crate::fold::fold;
use crate::item::ItemSummary;
use crate::limits::SHORT_QUERY_RECENT_LIMIT;
use crate::store_reader::{clamp_i64, row_to_summary, StoreReader};

pub(crate) const SQL_SEARCH_FTS: &str =
    "SELECT i.id, i.kind, i.mime, i.preview, i.thumb_path, i.width, i.height, i.pinned, i.created_at, i.last_used_at
     FROM items i
     WHERE i.id IN (SELECT rowid FROM items_fts WHERE items_fts MATCH ?1)
     ORDER BY i.pinned DESC, i.last_used_at DESC, i.id DESC
     LIMIT ?2 OFFSET ?3";

pub(crate) const SQL_SEARCH_SHORT: &str =
    "SELECT id, kind, mime, preview, thumb_path, width, height, pinned, created_at, last_used_at
     FROM (
         SELECT id, kind, mime, preview, thumb_path, width, height, pinned, created_at, last_used_at, folded
         FROM items
         ORDER BY pinned DESC, last_used_at DESC, id DESC
         LIMIT ?1
     )
     WHERE folded LIKE ?2 ESCAPE '\\'
     ORDER BY pinned DESC, last_used_at DESC, id DESC
     LIMIT ?3 OFFSET ?4";

/// Search clipboard items using accent-folded substring matching.
///
/// - Empty/whitespace queries return `list_recent(limit, offset)`.
/// - Queries with >= 3 folded characters use FTS5 `trigram` (`MATCH`).
/// - Queries with 1-2 folded characters use `LIKE` over the top 500 items ordered by
///   `pinned DESC, last_used_at DESC, id DESC` so pinned items remain searchable.
pub fn search_items(
    reader: &StoreReader,
    query: &str,
    limit: usize,
    offset: usize,
) -> Result<Vec<ItemSummary>> {
    let folded = fold(query.trim());
    if folded.is_empty() {
        return reader.list_recent(limit, offset);
    }

    if folded.chars().count() >= 3 {
        let fts_query = escape_fts5_phrase(&folded);
        let mut stmt = reader.conn().prepare(SQL_SEARCH_FTS)?;
        let rows = stmt.query_map(
            params![fts_query, clamp_i64(limit), clamp_i64(offset)],
            row_to_summary,
        )?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    } else {
        let pattern = format!("%{}%", escape_like(&folded));
        let mut stmt = reader.conn().prepare(SQL_SEARCH_SHORT)?;
        let rows = stmt.query_map(
            params![
                SHORT_QUERY_RECENT_LIMIT as i64,
                pattern,
                clamp_i64(limit),
                clamp_i64(offset)
            ],
            row_to_summary,
        )?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }
}

fn escape_fts5_phrase(input: &str) -> String {
    format!("\"{}\"", input.replace('"', "\"\""))
}

fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::init_schema;
    use rusqlite::Connection;

    #[test]
    fn short_query_uses_items_recent_index() {
        let mut conn = Connection::open_in_memory().expect("in-memory");
        init_schema(&mut conn).expect("init schema");

        let mut stmt = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {SQL_SEARCH_SHORT}"))
            .expect("prepare explain");
        let details: Vec<String> = stmt
            .query_map(params![500i64, "%ab%", 50i64, 0i64], |row| {
                row.get::<_, String>(3)
            })
            .expect("query explain")
            .map(|r| r.expect("detail"))
            .collect();
        let joined = details.join(" | ");
        assert!(
            joined.contains("USING INDEX items_recent"),
            "expected USING INDEX items_recent, got: {joined}"
        );
        assert!(
            !joined.contains("RIGHT PART OF ORDER BY"),
            "unexpected RIGHT PART OF ORDER BY in plan: {joined}"
        );
    }
}
