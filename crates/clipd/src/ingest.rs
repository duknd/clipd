// SPDX-License-Identifier: GPL-3.0-or-later

//! Background ingest and store-writer worker thread.

use std::io::Cursor;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use clipd_core::limits::{
    MAX_IMAGE_BYTES, MAX_IMAGE_HEIGHT, MAX_IMAGE_WIDTH, MAX_TEXT_BYTES, THUMBNAIL_MAX_DIM,
};
use clipd_core::{purge_expired, AppPaths, InsertOutcome, NewImageItem, StoreWriter, TtlSetting};
use log::{debug, error, warn};

use crate::backend::ClipContent;

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Commands accepted by the dedicated `StoreWriter` worker thread.
pub enum WriterCmd {
    Ingest(ClipContent),
    Touch(i64),
    SetPinned {
        id: i64,
        pinned: bool,
        reply: async_channel::Sender<bool>,
    },
    Delete {
        id: i64,
        reply: async_channel::Sender<bool>,
    },
    ClearAll {
        reply: async_channel::Sender<usize>,
    },
    PurgeExpired {
        ttl: TtlSetting,
        reply: async_channel::Sender<usize>,
    },
    Shutdown,
}

/// Handle to send write/ingest operations off the GTK main thread.
#[derive(Clone)]
pub struct WriterHandle {
    tx: async_channel::Sender<WriterCmd>,
}

impl WriterHandle {
    /// Spawn the dedicated writer thread owning `StoreWriter`.
    pub fn spawn(
        paths: AppPaths,
        on_change_tx: Option<async_channel::Sender<()>>,
    ) -> clipd_core::Result<Self> {
        let mut writer = StoreWriter::open(&paths)?;
        let (tx, rx) = async_channel::unbounded::<WriterCmd>();

        thread::Builder::new()
            .name("clipd-writer".into())
            .spawn(move || {
                while let Ok(cmd) = rx.recv_blocking() {
                    match cmd {
                        WriterCmd::Ingest(content) => {
                            if ingest_one(&mut writer, content) {
                                if let Some(notify) = &on_change_tx {
                                    let _ = notify.try_send(());
                                }
                            }
                        }
                        WriterCmd::Touch(id) => {
                            let _ = writer.touch(id, unix_now());
                        }
                        WriterCmd::SetPinned { id, pinned, reply } => {
                            let ok = writer.set_pinned(id, pinned).unwrap_or(false);
                            let _ = reply.try_send(ok);
                        }
                        WriterCmd::Delete { id, reply } => {
                            let ok = writer.delete(id).unwrap_or(false);
                            let _ = reply.try_send(ok);
                        }
                        WriterCmd::ClearAll { reply } => {
                            let count = writer.clear_all().unwrap_or(0);
                            let _ = reply.try_send(count);
                        }
                        WriterCmd::PurgeExpired { ttl, reply } => {
                            let count = purge_expired(&mut writer, ttl, unix_now()).unwrap_or(0);
                            if count > 0 {
                                if let Some(notify) = &on_change_tx {
                                    let _ = notify.try_send(());
                                }
                            }
                            let _ = reply.try_send(count);
                        }
                        WriterCmd::Shutdown => break,
                    }
                }
            })
            .map_err(clipd_core::ClipdError::Io)?;

        Ok(Self { tx })
    }

    pub fn ingest(&self, content: ClipContent) {
        let _ = self.tx.try_send(WriterCmd::Ingest(content));
    }

    pub fn touch(&self, id: i64) {
        let _ = self.tx.try_send(WriterCmd::Touch(id));
    }

    pub async fn set_pinned(&self, id: i64, pinned: bool) -> bool {
        let (reply, rx) = async_channel::bounded(1);
        if self
            .tx
            .send(WriterCmd::SetPinned { id, pinned, reply })
            .await
            .is_err()
        {
            return false;
        }
        rx.recv().await.unwrap_or(false)
    }

    pub async fn delete(&self, id: i64) -> bool {
        let (reply, rx) = async_channel::bounded(1);
        if self.tx.send(WriterCmd::Delete { id, reply }).await.is_err() {
            return false;
        }
        rx.recv().await.unwrap_or(false)
    }

    pub async fn clear_all(&self) -> usize {
        let (reply, rx) = async_channel::bounded(1);
        if self.tx.send(WriterCmd::ClearAll { reply }).await.is_err() {
            return 0;
        }
        rx.recv().await.unwrap_or(0)
    }

    pub async fn purge_expired(&self, ttl: TtlSetting) -> usize {
        let (reply, rx) = async_channel::bounded(1);
        if self
            .tx
            .send(WriterCmd::PurgeExpired { ttl, reply })
            .await
            .is_err()
        {
            return 0;
        }
        rx.recv().await.unwrap_or(0)
    }

    pub fn shutdown(&self) {
        let _ = self.tx.try_send(WriterCmd::Shutdown);
    }
}

fn ingest_one(writer: &mut StoreWriter, content: ClipContent) -> bool {
    let now = unix_now();
    match content {
        ClipContent::Text(text) => {
            if text.is_empty() || text.len() > MAX_TEXT_BYTES {
                return false;
            }
            match writer.insert_text("text/plain", &text, now) {
                Ok(InsertOutcome::Inserted(_) | InsertOutcome::Bumped(_)) => true,
                Ok(InsertOutcome::SkippedTooLarge | InsertOutcome::SkippedEmpty) => false,
                Err(err) => {
                    error!("failed to store text item: {err}");
                    false
                }
            }
        }
        ClipContent::Image { png } => {
            if png.len() > MAX_IMAGE_BYTES {
                warn!("ignoring PNG exceeding {MAX_IMAGE_BYTES} bytes");
                return false;
            }
            let Some((width, height)) = parse_png_ihdr_dimensions(&png) else {
                warn!("ignoring invalid PNG payload (missing/corrupt IHDR)");
                return false;
            };
            if width == 0 || height == 0 || width > MAX_IMAGE_WIDTH || height > MAX_IMAGE_HEIGHT {
                warn!("ignoring PNG with out-of-bounds dimensions {width}x{height}");
                return false;
            }

            let thumb_bytes = match build_png_thumbnail(&png, THUMBNAIL_MAX_DIM) {
                Ok(bytes) => bytes,
                Err(err) => {
                    debug!("thumbnail generation failed, storing without thumb: {err}");
                    Vec::new()
                }
            };

            let item = NewImageItem {
                mime: "image/png",
                png_bytes: &png,
                thumb_bytes: &thumb_bytes,
                width,
                height,
            };
            match writer.insert_image(&item, now) {
                Ok(InsertOutcome::Inserted(_) | InsertOutcome::Bumped(_)) => true,
                Ok(InsertOutcome::SkippedTooLarge | InsertOutcome::SkippedEmpty) => false,
                Err(err) => {
                    error!("failed to store image item: {err}");
                    false
                }
            }
        }
    }
}

/// Inspect PNG `IHDR` chunk header without allocating pixel buffers (anti-bomb guard).
pub fn parse_png_ihdr_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != PNG_MAGIC || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((width, height))
}

/// Decode a PNG and downscale it proportionally so max(width, height) <= `max_dim`.
pub fn build_png_thumbnail(png_bytes: &[u8], max_dim: u32) -> Result<Vec<u8>, String> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let info = reader.info();
    let src_w = info.width;
    let src_h = info.height;
    let color_type = info.color_type;

    let mut raw = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut raw).map_err(|e| e.to_string())?;
    let pixels = &raw[..frame.buffer_size()];

    let rgba = to_rgba8(pixels, src_w as usize, src_h as usize, color_type)?;
    let (dst_w, dst_h) = fit_dimensions(src_w, src_h, max_dim);
    let resized = resize_rgba(&rgba, src_w, src_h, dst_w, dst_h);

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, dst_w, dst_h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&resized)
            .map_err(|e| e.to_string())?;
    }
    Ok(out)
}

fn to_rgba8(
    pixels: &[u8],
    w: usize,
    h: usize,
    color_type: png::ColorType,
) -> Result<Vec<u8>, String> {
    let expected_px = w.checked_mul(h).ok_or("image dimensions overflow")?;
    let mut out = Vec::with_capacity(expected_px * 4);
    match color_type {
        png::ColorType::Rgba => {
            if pixels.len() < expected_px * 4 {
                return Err("truncated RGBA buffer".into());
            }
            out.extend_from_slice(&pixels[..expected_px * 4]);
        }
        png::ColorType::Rgb => {
            if pixels.len() < expected_px * 3 {
                return Err("truncated RGB buffer".into());
            }
            for &chunk in pixels[..expected_px * 3].as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            if pixels.len() < expected_px * 2 {
                return Err("truncated GrayA buffer".into());
            }
            for &chunk in pixels[..expected_px * 2].as_chunks::<2>().0 {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
        }
        png::ColorType::Grayscale => {
            if pixels.len() < expected_px {
                return Err("truncated Gray buffer".into());
            }
            for &g in &pixels[..expected_px] {
                out.extend_from_slice(&[g, g, g, 255]);
            }
        }
        png::ColorType::Indexed => return Err("unexpected indexed PNG after EXPAND".into()),
    }
    Ok(out)
}

fn fit_dimensions(src_w: u32, src_h: u32, max_dim: u32) -> (u32, u32) {
    if src_w <= max_dim && src_h <= max_dim {
        return (src_w.max(1), src_h.max(1));
    }
    if src_w >= src_h {
        let dst_h = ((src_h as u64 * max_dim as u64) / src_w as u64).max(1) as u32;
        (max_dim, dst_h)
    } else {
        let dst_w = ((src_w as u64 * max_dim as u64) / src_h as u64).max(1) as u32;
        (dst_w, max_dim)
    }
}

fn resize_rgba(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    if src_w == dst_w && src_h == dst_h {
        return src.to_vec();
    }
    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    for dy in 0..dst_h {
        let sy = ((dy as u64 * src_h as u64) / dst_h as u64).min(src_h as u64 - 1) as usize;
        for dx in 0..dst_w {
            let sx = ((dx as u64 * src_w as u64) / dst_w as u64).min(src_w as u64 - 1) as usize;
            let s_idx = (sy * src_w as usize + sx) * 4;
            let d_idx = (dy as usize * dst_w as usize + dx as usize) * 4;
            out[d_idx..d_idx + 4].copy_from_slice(&src[s_idx..s_idx + 4]);
        }
    }
    out
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ihdr_and_builds_thumbnail() {
        let mut png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png, 512, 256);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().expect("header");
            w.write_image_data(&vec![128u8; 512 * 256 * 4])
                .expect("data");
        }

        assert_eq!(parse_png_ihdr_dimensions(&png), Some((512, 256)));
        let thumb = build_png_thumbnail(&png, 256).expect("thumb");
        assert_eq!(parse_png_ihdr_dimensions(&thumb), Some((256, 128)));
    }
}
