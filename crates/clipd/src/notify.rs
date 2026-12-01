// SPDX-License-Identifier: GPL-3.0-or-later

//! Desktop notification helpers via `gio::Notification`.

use gio::prelude::*;
use gio::{Application, Notification};

/// Send a non-intrusive fallback notification when auto-paste cannot be performed safely.
pub fn notify_copied(app: &Application) {
    notify_message(app, "clipd", "Đã copy, nhấn Ctrl+V để dán");
}

/// Send an informational notification from the running `gio::Application`.
pub fn notify_message(app: &Application, title: &str, body: &str) {
    let notif = Notification::new(title);
    notif.set_body(Some(body));
    app.send_notification(Some("clipd-status"), &notif);
}
