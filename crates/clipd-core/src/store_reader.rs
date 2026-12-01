// SPDX-License-Identifier: GPL-3.0-or-later

//! Concurrent read-only SQLite store for UI listing, search, and lazy item loading.

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Row};

use crate::error::{ClipdError, Result};
use crate::item::{ItemDetail, ItemKind, ItemSummary};
use crate::paths::AppPaths;

pub(crate) const SQL_LIST_RECENT: &str =
    "SELECT id, kind, mime, preview, thumb_path, width, height, pinned, created_at, last_used_at
     FROM items
     ORDER BY pinned DESC, last_used_at DESC, id DESC
     LIMIT ?1 OFFSET ?2";

pub(crate) const SQL_LIST_PINNED: &str =
    "SELECT id, kind, mime, preview, thumb_path, width, height, pinned, created_at, last_used_at
     FROM items
     WHERE pinned = 1
     ORDER BY last_used_at DESC, id DESC
     LIMIT ?1 OFFSET ?2";

/// Read-only SQLite handle safe to use on UI/query threads concurrently with `StoreWriter`.
///
/// Callers must not hold open read transactions across UI waits so `StoreWriter::checkpoint_truncate`
/// can scrub WAL pages promptly. All query methods collect results before returning.
pub struct StoreReader {
    conn: Connection,
}

impl StoreReader {
    /// Open the database in read-only mode (requires `StoreWriter::open` to have initialized it).
    pub fn open(paths: &AppPaths) -> Result<Self> {
        let conn = Connection::open_with_flags(
            &paths.db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.execute_batch("PRAGMA query_only = ON; PRAGMA busy_timeout = 2000;")?;
        Ok(Self { conn })
    }

    /// List items ordered by pinned first, then most recently used (`LIMIT`/`OFFSET`).
    pub fn list_recent(&self, limit: usize, offset: usize) -> Result<Vec<ItemSummary>> {
        let mut stmt = self.conn.prepare(SQL_LIST_RECENT)?;
        let rows = stmt.query_map(params![clamp_i64(limit), clamp_i64(offset)], row_to_summary)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    /// List only pinned items ordered by most recently used.
    pub fn list_pinned(&self, limit: usize, offset: usize) -> Result<Vec<ItemSummary>> {
        let mut stmt = self.conn.prepare(SQL_LIST_PINNED)?;
        let rows = stmt.query_map(params![clamp_i64(limit), clamp_i64(offset)], row_to_summary)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    /// Lazily load full text or image path for an item when selected.
    pub fn load_full(&self, id: i64) -> Result<Option<ItemDetail>> {
        let row = self
            .conn
            .query_row(
                "SELECT id, kind, mime, preview, thumb_path, width, height, pinned, created_at, last_used_at,
                        text, img_path, hash
                 FROM items
                 WHERE id = ?1",
                params![id],
                |row| {
                    let summary = row_to_summary(row)?;
                    Ok(ItemDetail {
                        summary,
                        text: row.get(10)?,
                        img_path: row.get(11)?,
                        hash: row.get(12)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Total number of items currently stored.
    pub fn count(&self) -> Result<usize> {
        let total: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM items", [], |row| row.get(0))?;
        Ok(total as usize)
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }
}

pub(crate) fn clamp_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) fn row_to_summary(row: &Row<'_>) -> rusqlite::Result<ItemSummary> {
    let kind_str: String = row.get(1)?;
    let kind = ItemKind::parse(&kind_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            1,
            rusqlite::types::Type::Text,
            Box::new(ClipdError::InvalidData(format!(
                "unknown item kind: {kind_str}"
            ))),
        )
    })?;
    let pinned_int: i64 = row.get(7)?;
    let width: Option<i64> = row.get(5)?;
    let height: Option<i64> = row.get(6)?;

    Ok(ItemSummary {
        id: row.get(0)?,
        kind,
        mime: row.get(2)?,
        preview: row.get(3)?,
        thumb_path: row.get(4)?,
        width: width.map(|v| v as u32),
        height: height.map(|v| v as u32),
        pinned: pinned_int != 0,
        created_at: row.get(8)?,
        last_used_at: row.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::init_schema;

    #[test]
    fn list_queries_use_index_without_temp_btree() {
        let mut conn = Connection::open_in_memory().expect("in-memory");
        init_schema(&mut conn).expect("init schema");

        for sql in [SQL_LIST_RECENT, SQL_LIST_PINNED] {
            let mut stmt = conn
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .expect("prepare explain");
            let details: Vec<String> = stmt
                .query_map(params![50i64, 0i64], |row| row.get::<_, String>(3))
                .expect("query explain")
                .map(|r| r.expect("detail"))
                .collect();
            let joined = details.join(" | ");
            assert!(
                !joined.contains("TEMP B-TREE"),
                "unexpected TEMP B-TREE in plan: {joined}"
            );
        }
    }
}
