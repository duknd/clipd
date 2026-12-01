// SPDX-License-Identifier: GPL-3.0-or-later

//! SQLite schema initialization and versioned migrations.

use rusqlite::{Connection, TransactionBehavior};

use crate::error::{ClipdError, Result};

/// Current database schema version (`PRAGMA user_version`).
pub const SCHEMA_VERSION: i32 = 1;

const MIGRATION_V1: &str = r#"
CREATE TABLE items(
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    mime TEXT NOT NULL,
    hash BLOB NOT NULL UNIQUE,
    text TEXT,
    folded TEXT,
    preview TEXT NOT NULL,
    img_path TEXT,
    thumb_path TEXT,
    width INTEGER,
    height INTEGER,
    pinned INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL
);

CREATE INDEX items_recent ON items(pinned, last_used_at, id);

CREATE VIRTUAL TABLE items_fts USING fts5(
    folded,
    content='items',
    content_rowid='id',
    tokenize='trigram'
);

INSERT INTO items_fts(items_fts, rank) VALUES('secure-delete', 1);

CREATE TRIGGER items_ai AFTER INSERT ON items BEGIN
    INSERT INTO items_fts(rowid, folded) VALUES (new.id, new.folded);
END;

CREATE TRIGGER items_ad AFTER DELETE ON items BEGIN
    INSERT INTO items_fts(items_fts, rowid, folded) VALUES ('delete', old.id, old.folded);
END;

CREATE TRIGGER items_au AFTER UPDATE OF folded ON items BEGIN
    INSERT INTO items_fts(items_fts, rowid, folded) VALUES ('delete', old.id, old.folded);
    INSERT INTO items_fts(rowid, folded) VALUES (new.id, new.folded);
END;

PRAGMA user_version = 1;
"#;

/// Configure connection PRAGMAs and run pending migrations idempotently.
pub fn init_schema(conn: &mut Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA secure_delete = ON;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current_version: i32 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if current_version > SCHEMA_VERSION {
        return Err(ClipdError::InvalidData(format!(
            "unsupported schema version {current_version} (expected <= {SCHEMA_VERSION})"
        )));
    }
    if current_version < 1 {
        tx.execute_batch(MIGRATION_V1)?;
    }
    tx.commit()?;

    Ok(())
}
