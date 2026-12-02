// SPDX-License-Identifier: GPL-3.0-or-later
/* exported ClipdIndicator */
/* global imports */

const { Gio, GObject, St } = imports.gi;
const PanelMenu = imports.ui.panelMenu;
const PopupMenu = imports.ui.popupMenu;

const ICON_NAMES = ['io.github.duknd.Clipd-symbolic', 'edit-paste-symbolic'];

/** Top bar button with the clipd tray menu. */
var ClipdIndicator = GObject.registerClass(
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
