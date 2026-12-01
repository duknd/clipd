// SPDX-License-Identifier: GPL-3.0-or-later

//! Domain models for clipboard history items.

use std::fmt;

/// Kind of clipboard payload stored in `items`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Text,
    Image,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "text" => Some(Self::Text),
            "image" => Some(Self::Image),
            _ => None,
        }
    }
}

impl fmt::Display for ItemKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Lightweight item metadata + preview returned by list/search queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemSummary {
    pub id: i64,
    pub kind: ItemKind,
    pub mime: String,
    pub preview: String,
    pub thumb_path: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub pinned: bool,
    pub created_at: i64,
    pub last_used_at: i64,
}

/// Full item payload loaded lazily when the user selects an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemDetail {
    pub summary: ItemSummary,
    pub text: Option<String>,
    pub img_path: Option<String>,
    pub hash: Vec<u8>,
}

/// Input payload for inserting an image item.
#[derive(Debug, Clone)]
pub struct NewImageItem<'a> {
    pub mime: &'a str,
    pub png_bytes: &'a [u8],
    pub thumb_bytes: &'a [u8],
    pub width: u32,
    pub height: u32,
}

/// Result of attempting to insert a clipboard item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertOutcome {
    /// A new row was created with the given `id`.
    Inserted(i64),
    /// An identical payload already existed; its `last_used_at` was bumped.
    Bumped(i64),
    /// Item exceeded per-item size/dimension limits and was ignored.
    SkippedTooLarge,
    /// Text item was empty and was ignored.
    SkippedEmpty,
}
