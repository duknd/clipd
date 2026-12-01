// SPDX-License-Identifier: GPL-3.0-or-later

//! Diacritic folding (including Vietnamese `đ`/`Đ`) and preview generation.

use unicode_normalization::UnicodeNormalization;

use crate::limits::PREVIEW_MAX_CHARS;

/// Fold text for accent-insensitive search:
/// lowercase, map `đ` -> `d`, NFD decompose, and strip combining marks.
pub fn fold(input: &str) -> String {
    let lower = input.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    for ch in lower.chars() {
        if ch == 'đ' {
            out.push('d');
            continue;
        }
        for decomposed in ch.nfd() {
            if !is_combining_mark(decomposed) {
                out.push(decomposed);
            }
        }
    }
    out
}

/// Build a single-line preview capped at `PREVIEW_MAX_CHARS` characters.
pub fn make_preview(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut prev_space = true;

    for ch in text.chars() {
        let mapped = if ch.is_whitespace() { ' ' } else { ch };
        if mapped == ' ' {
            if prev_space {
                continue;
            }
            prev_space = true;
        } else {
            prev_space = false;
        }

        if count >= PREVIEW_MAX_CHARS {
            break;
        }
        out.push(mapped);
        count += 1;
    }

    if out.ends_with(' ') {
        out.pop();
    }
    out
}

#[inline]
fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_vietnamese_diacritics_and_d_stroke() {
        assert_eq!(fold("Đường Nguyễn Huệ"), "duong nguyen hue");
        assert_eq!(fold("Tiếng Việt có dấu"), "tieng viet co dau");
        assert_eq!(fold("ĐẶNG"), "dang");
        // Precomposed vs decomposed (NFD) input produce identical output
        let nfd_input: String = "Tiếng Việt".nfd().collect();
        assert_eq!(fold(&nfd_input), "tieng viet");
    }

    #[test]
    fn preview_collapses_whitespace_and_caps_length() {
        assert_eq!(make_preview("  hello \n\t world  "), "hello world");
        let long = "a".repeat(250);
        assert_eq!(make_preview(&long).chars().count(), PREVIEW_MAX_CHARS);
    }
}
