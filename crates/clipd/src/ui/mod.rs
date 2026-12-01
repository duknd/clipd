// SPDX-License-Identifier: GPL-3.0-or-later

//! GTK4 popup UI modules.

#[cfg(feature = "gui")]
pub mod clip_object;
#[cfg(feature = "gui")]
pub mod layer;
#[cfg(feature = "gui")]
pub mod list_model;
#[cfg(feature = "gui")]
pub mod popup;
#[cfg(feature = "gui")]
pub mod popup_keys;
#[cfg(feature = "gui")]
pub mod row;
#[cfg(feature = "gui")]
pub mod settings_popover;
#[cfg(feature = "gui")]
pub mod thumb_cache;

/// Return `true` when Delete should remove the selected history item rather than edit search.
pub fn should_delete_item(search_empty: bool, shift: bool) -> bool {
    search_empty || shift
}

/// Format a unix timestamp into a concise relative Vietnamese label.
pub fn format_relative_time(created_or_used: i64, now: i64) -> String {
    let diff = now.saturating_sub(created_or_used).max(0);
    if diff < 60 {
        "Vừa xong".to_string()
    } else if diff < 3_600 {
        format!("{} phút trước", diff / 60)
    } else if diff < 86_400 {
        format!("{} giờ trước", diff / 3_600)
    } else {
        format!("{} ngày trước", diff / 86_400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_relative_timestamps() {
        assert_eq!(format_relative_time(1000, 1020), "Vừa xong");
        assert_eq!(format_relative_time(1000, 1300), "5 phút trước");
        assert_eq!(format_relative_time(1000, 8200), "2 giờ trước");
        assert_eq!(format_relative_time(1000, 200_000), "2 ngày trước");
    }

    #[test]
    fn delete_item_only_when_search_empty_or_shift_held() {
        assert!(should_delete_item(true, false));
        assert!(should_delete_item(false, true));
        assert!(should_delete_item(true, true));
        assert!(!should_delete_item(false, false));
    }
}
