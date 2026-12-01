// SPDX-License-Identifier: GPL-3.0-or-later

//! Single-writer SQLite store and atomic media file management.

use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path};

use log::warn;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::error::Result;
use crate::fold::{fold, make_preview};
use crate::item::{InsertOutcome, ItemKind, NewImageItem};
use crate::limits::{MAX_IMAGE_BYTES, MAX_IMAGE_HEIGHT, MAX_IMAGE_WIDTH, MAX_TEXT_BYTES};
use crate::paths::{write_atomic_0600, AppPaths};
use crate::schema::init_schema;

/// Owns the read-write SQLite connection; intended to live on a dedicated writer thread.
pub struct StoreWriter {
    conn: Connection,
    paths: AppPaths,
}

impl StoreWriter {
    /// Open or initialize the database and enforce `0700`/`0600` permissions.
    pub fn open(paths: &AppPaths) -> Result<Self> {
        paths.ensure_dirs()?;
        if !paths.db_path.exists() {
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            opts.mode(0o600);
            match opts.open(&paths.db_path) {
                Ok(_) => {}
                Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err.into()),
            }
        }
        let mut conn = Connection::open(&paths.db_path)?;
        init_schema(&mut conn)?;
        paths.enforce_db_permissions()?;
        Ok(Self {
            conn,
            paths: paths.clone(),
        })
    }

    /// Insert a text item, or bump `last_used_at` if an item with the same SHA-256 already exists.
    pub fn insert_text(&mut self, mime: &str, text: &str, now: i64) -> Result<InsertOutcome> {
        if text.is_empty() {
            return Ok(InsertOutcome::SkippedEmpty);
        }
        if text.len() > MAX_TEXT_BYTES {
            warn!(
                "skipping text item: {} bytes exceeds {} limit",
                text.len(),
                MAX_TEXT_BYTES
            );
            return Ok(InsertOutcome::SkippedTooLarge);
        }

        let hash = sha256_bytes(text.as_bytes());
        if let Some(id) = self.bump_by_hash(&hash, now)? {
            return Ok(InsertOutcome::Bumped(id));
        }

        let folded = fold(text);
        let preview = make_preview(text);

        self.conn.execute(
            "INSERT INTO items(kind, mime, hash, text, folded, preview, created_at, last_used_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                ItemKind::Text.as_str(),
                mime,
                &hash[..],
                text,
                folded,
                preview,
                now
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(InsertOutcome::Inserted(id))
    }

    /// Insert an image item (PNG + optional thumbnail), or bump `last_used_at` on duplicate SHA-256.
    pub fn insert_image(&mut self, item: &NewImageItem<'_>, now: i64) -> Result<InsertOutcome> {
        if item.png_bytes.len() > MAX_IMAGE_BYTES
            || item.width == 0
            || item.height == 0
            || item.width > MAX_IMAGE_WIDTH
            || item.height > MAX_IMAGE_HEIGHT
        {
            warn!(
                "skipping image item: {} bytes, {}x{} px exceeds limits",
                item.png_bytes.len(),
                item.width,
                item.height
            );
            return Ok(InsertOutcome::SkippedTooLarge);
        }

        let hash = sha256_bytes(item.png_bytes);
        if let Some(id) = self.bump_by_hash(&hash, now)? {
            return Ok(InsertOutcome::Bumped(id));
        }

        let hex_hash = hex_encode(&hash);
        let rel_img = format!("img/{hex_hash}.png");
        let full_img = self.paths.data_dir.join(&rel_img);
        write_atomic_0600(&full_img, item.png_bytes)?;

        let rel_thumb = if !item.thumb_bytes.is_empty() {
            let rel = format!("thumb/{hex_hash}.png");
            let full_thumb = self.paths.data_dir.join(&rel);
            if let Err(err) = write_atomic_0600(&full_thumb, item.thumb_bytes) {
                let _ = fs::remove_file(&full_img);
                return Err(err);
            }
            Some(rel)
        } else {
            None
        };

        let preview = format!("Image {}×{}", item.width, item.height);
        let db_res = self.conn.execute(
            "INSERT INTO items(kind, mime, hash, folded, preview, img_path, thumb_path, width, height, created_at, last_used_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![
                ItemKind::Image.as_str(),
                item.mime,
                &hash[..],
                "",
                preview,
                rel_img,
                rel_thumb,
                item.width,
                item.height,
                now
            ],
        );

        if let Err(err) = db_res {
            remove_item_files(&self.paths.data_dir, Some(&rel_img), rel_thumb.as_deref());
            return Err(err.into());
        }

        let id = self.conn.last_insert_rowid();
        Ok(InsertOutcome::Inserted(id))
    }

    /// Update `last_used_at` for an existing item without touching `folded` or FTS5.
    pub fn touch(&mut self, id: i64, now: i64) -> Result<bool> {
        let updated = self.conn.execute(
            "UPDATE items SET last_used_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        Ok(updated > 0)
    }

    /// Pin or unpin an item without touching `folded` or FTS5.
    pub fn set_pinned(&mut self, id: i64, pinned: bool) -> Result<bool> {
        let updated = self.conn.execute(
            "UPDATE items SET pinned = ?1 WHERE id = ?2",
            params![i32::from(pinned), id],
        )?;
        Ok(updated > 0)
    }

    /// Delete a single item and any associated image/thumbnail files.
    pub fn delete(&mut self, id: i64) -> Result<bool> {
        let paths: Option<(Option<String>, Option<String>)> = self
            .conn
            .query_row(
                "SELECT img_path, thumb_path FROM items WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        let Some((img_path, thumb_path)) = paths else {
            return Ok(false);
        };

        let deleted = self
            .conn
            .execute("DELETE FROM items WHERE id = ?1", params![id])?;
        remove_item_files(
            &self.paths.data_dir,
            img_path.as_deref(),
            thumb_path.as_deref(),
        );
        if deleted > 0 {
            let _ = self.checkpoint_truncate()?;
        }
        Ok(deleted > 0)
    }

    /// Delete all unpinned items, remove their media files, and truncate WAL.
    pub fn clear_all(&mut self) -> Result<usize> {
        let media = {
            let mut stmt = self
                .conn
                .prepare("SELECT img_path, thumb_path FROM items WHERE pinned = 0")?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                ))
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };

        let deleted = self
            .conn
            .execute("DELETE FROM items WHERE pinned = 0", [])?;

        for (img_path, thumb_path) in media {
            remove_item_files(
                &self.paths.data_dir,
                img_path.as_deref(),
                thumb_path.as_deref(),
            );
        }

        if deleted > 0 {
            let _ = self.checkpoint_truncate()?;
        }
        Ok(deleted)
    }

    /// Run `PRAGMA wal_checkpoint(TRUNCATE)` to scrub deleted pages from the WAL file.
    /// Returns `true` if the checkpoint completed without busy contention, `false` otherwise.
    pub fn checkpoint_truncate(&mut self) -> Result<bool> {
        let busy: i64 = self
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
        self.paths.enforce_db_permissions()?;
        if busy != 0 {
            warn!("wal_checkpoint(TRUNCATE) busy={busy}; deleted pages remain in WAL until next checkpoint");
            return Ok(false);
        }
        Ok(true)
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub(crate) fn data_dir(&self) -> &Path {
        &self.paths.data_dir
    }

    fn bump_by_hash(&self, hash: &[u8; 32], now: i64) -> Result<Option<i64>> {
        let id: Option<i64> = self
            .conn
            .query_row(
                "UPDATE items SET last_used_at = ?1 WHERE hash = ?2 RETURNING id",
                params![now, &hash[..]],
                |row| row.get(0),
            )
            .optional()?;
        Ok(id)
    }
}

pub(crate) fn remove_item_files(data_dir: &Path, img_path: Option<&str>, thumb_path: Option<&str>) {
    for rel in [img_path, thumb_path].into_iter().flatten() {
        let rel_path = Path::new(rel);
        if !rel_path
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        {
            warn!("refusing to remove non-relative media path: {rel}");
            continue;
        }
        let full = data_dir.join(rel_path);
        if let Err(err) = fs::remove_file(&full) {
            if err.kind() != ErrorKind::NotFound {
                warn!("failed to remove media file {}: {err}", full.display());
            }
        }
    }
}

fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
