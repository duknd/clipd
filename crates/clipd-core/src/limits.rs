// SPDX-License-Identifier: GPL-3.0-or-later

//! Per-item size limits and operational constants.

/// Maximum text item size in bytes (10 MiB).
pub const MAX_TEXT_BYTES: usize = 10 * 1024 * 1024;

/// Maximum PNG image payload size in bytes (32 MiB).
pub const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;

/// Maximum image width in pixels.
pub const MAX_IMAGE_WIDTH: u32 = 16_384;

/// Maximum image height in pixels.
pub const MAX_IMAGE_HEIGHT: u32 = 16_384;

/// Maximum number of characters kept in the `preview` column for text items.
pub const PREVIEW_MAX_CHARS: usize = 200;

/// Maximum width/height in pixels for generated thumbnails.
pub const THUMBNAIL_MAX_DIM: u32 = 256;

/// Number of expired rows deleted per batch during TTL purge.
pub const TTL_BATCH_SIZE: usize = 500;

/// Number of recent items scanned via `LIKE` when query length < 3 chars.
pub const SHORT_QUERY_RECENT_LIMIT: usize = 500;
