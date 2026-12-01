// SPDX-License-Identifier: GPL-3.0-or-later

//! TTL expiration policy and batched purging.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::limits::TTL_BATCH_SIZE;
use crate::store_writer::{remove_item_files, StoreWriter};

/// Configured retention duration for unpinned clipboard items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TtlSetting {
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "1h")]
    OneHour,
    #[serde(rename = "12h")]
    TwelveHours,
    #[default]
    #[serde(rename = "24h")]
    TwentyFourHours,
    #[serde(rename = "7d")]
    SevenDays,
}

impl TtlSetting {
    /// Return retention duration in seconds, or `None` when TTL is disabled.
    pub fn as_secs(self) -> Option<i64> {
        match self {
            Self::Off => None,
            Self::OneHour => Some(3_600),
            Self::TwelveHours => Some(12 * 3_600),
            Self::TwentyFourHours => Some(24 * 3_600),
            Self::SevenDays => Some(7 * 24 * 3_600),
        }
    }

    /// Return canonical string representation matching TOML config.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::OneHour => "1h",
            Self::TwelveHours => "12h",
            Self::TwentyFourHours => "24h",
            Self::SevenDays => "7d",
        }
    }
}

impl std::str::FromStr for TtlSetting {
    type Err = ();

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s {
            "off" => Ok(Self::Off),
            "1h" => Ok(Self::OneHour),
            "12h" => Ok(Self::TwelveHours),
            "24h" => Ok(Self::TwentyFourHours),
            "7d" => Ok(Self::SevenDays),
            _ => Err(()),
        }
    }
}

/// Purge expired unpinned items in batches of `TTL_BATCH_SIZE`, removing media files and
/// truncating the WAL once finished.
pub fn purge_expired(writer: &mut StoreWriter, ttl: TtlSetting, now: i64) -> Result<usize> {
    let Some(max_age) = ttl.as_secs() else {
        return Ok(0);
    };
    let cutoff = now.saturating_sub(max_age);
    let mut total_deleted = 0usize;

    loop {
        let batch: Vec<(i64, Option<String>, Option<String>)> = {
            let mut stmt = writer.conn_mut().prepare(
                "SELECT id, img_path, thumb_path
                 FROM items
                 WHERE pinned = 0 AND last_used_at < ?1
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![cutoff, TTL_BATCH_SIZE as i64], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };

        if batch.is_empty() {
            break;
        }

        let batch_len = batch.len();
        {
            let tx = writer.conn_mut().transaction()?;
            let mut del_stmt = tx.prepare("DELETE FROM items WHERE id = ?1")?;
            for (id, _, _) in &batch {
                del_stmt.execute(params![id])?;
            }
            drop(del_stmt);
            tx.commit()?;
        }

        let data_dir = writer.data_dir().to_path_buf();
        for (_, img_path, thumb_path) in batch {
            remove_item_files(&data_dir, img_path.as_deref(), thumb_path.as_deref());
        }

        total_deleted += batch_len;
        if batch_len < TTL_BATCH_SIZE {
            break;
        }
    }

    if total_deleted > 0 {
        let _ = writer.checkpoint_truncate()?;
    }

    Ok(total_deleted)
}
