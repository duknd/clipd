// SPDX-License-Identifier: GPL-3.0-or-later

import Gio from 'gi://Gio';
import GObject from 'gi://GObject';
import St from 'gi://St';

import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

const ICON_NAMES = ['io.github.duknd.Clipd-symbolic', 'edit-paste-symbolic'];

/** Top bar button with the clipd tray menu. */
export const ClipdIndicator = GObject.registerClass(
class ClipdIndicator extends PanelMenu.Button {
    _init(openHistory, runClipd) {
        super._init(0.0, 'clipd');
        this.add_child(new St.Icon({
            gicon: Gio.ThemedIcon.new_from_names(ICON_NAMES),
            style_class: 'system-status-icon',
        }));

        this.menu.addAction('Mở lịch sử', () => openHistory());

        // Clearing sits behind a submenu so one stray click cannot wipe the history.
        const clear = new PopupMenu.PopupSubMenuMenuItem('Xoá lịch sử');
        clear.menu.addAction('Xoá tất cả (giữ mục đã pin)', () => runClipd('--clear'));
        this.menu.addMenuItem(clear);

        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this.menu.addAction('Thoát clipd', () => runClipd('--quit'));
    }
});
