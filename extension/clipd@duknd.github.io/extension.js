// SPDX-License-Identifier: GPL-3.0-or-later
/* global global */

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import { ClipdIndicator } from './indicator.js';

const BUS_NAME = 'io.github.duknd.Clipd.Shell';
const OBJ_PATH = '/io/github/duknd/Clipd/Shell';
const DAEMON_NAME = 'io.github.duknd.Clipd';
const PROTOCOL_VERSION = 1;
const MAX_TEXT_BYTES = 10 * 1024 * 1024;
const MAX_IMAGE_BYTES = 32 * 1024 * 1024;
const TRANSFER_TIMEOUT_MS = 2000;
const PASTE_WINDOW_MS = 2000;
const FOCUS_TIMEOUT_MS = 300;

const DBUS_XML = `
<node>
  <interface name="io.github.duknd.Clipd.Shell">
    <method name="ProtocolVersion">
      <arg name="version" type="u" direction="out"/>
    </method>
    <method name="GetContent">
      <arg name="mime" type="s" direction="in"/>
      <arg name="data" type="ay" direction="out"/>
    </method>
    <method name="SetContent">
      <arg name="mime" type="s" direction="in"/>
      <arg name="data" type="ay" direction="in"/>
    </method>
    <method name="CaptureTarget">
      <arg name="window_id" type="t" direction="out"/>
      <arg name="wm_class" type="s" direction="out"/>
      <arg name="wm_class_instance" type="s" direction="out"/>
      <arg name="gtk_app_id" type="s" direction="out"/>
    </method>
    <method name="PasteInto">
      <arg name="window_id" type="t" direction="in"/>
      <arg name="key" type="s" direction="in"/>
    </method>
    <signal name="ClipboardChanged">
      <arg name="mimetypes" type="as"/>
    </signal>
  </interface>
</node>`;

export default class ClipdBridgeExtension extends Extension {
    enable() {
        this._dbus = null;
        this._ownBusId = 0;
        this._daemonWatchId = 0;
        this._daemonOwner = null;
        this._ownerChangedId = 0;
        this._ownSource = null;
        this._lastSetMonoUs = 0;
        this._keybindingActive = false;
        this._vkbd = null;
        this._indicator = null;
        this._settings = this.getSettings('org.gnome.shell.extensions.clipd');

        this._daemonWatchId = Gio.bus_watch_name(
            Gio.BusType.SESSION,
            DAEMON_NAME,
            Gio.BusNameWatcherFlags.NONE,
            (_conn, _name, owner) => {
                this._daemonOwner = owner || null;
            },
            () => {
                this._daemonOwner = null;
            }
        );

        this._dbus = Gio.DBusExportedObject.wrapJSObject(DBUS_XML, this);
        this._dbus.export(Gio.DBus.session, OBJ_PATH);
        this._ownBusId = Gio.bus_own_name(
            Gio.BusType.SESSION,
            BUS_NAME,
            Gio.BusNameOwnerFlags.NONE,
            null,
            null,
            null
        );

        const sel = global.display.get_selection();
        this._ownerChangedId = sel.connect('owner-changed', (selection, type, source) => {
            if (type !== Meta.SelectionType.SELECTION_CLIPBOARD)
                return;
            if (source && source === this._ownSource)
                return;
            const mimes = selection.get_mimetypes(type) || [];
            if (mimes.length > 0)
                this._dbus.emit_signal('ClipboardChanged', new GLib.Variant('(as)', [mimes]));
        });

        if (GLib.find_program_in_path('clipd')) {
            Main.wm.addKeybinding(
                'toggle-shortcut',
                this._settings,
                Meta.KeyBindingFlags.NONE,
                Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW,
                (_display, _window, binding) => this._onToggleShortcut(binding)
            );
            this._keybindingActive = true;

            this._indicator = new ClipdIndicator(
                () => this._onToggleShortcut(null),
                arg => this._runClipd(arg)
            );
            Main.panel.addToStatusArea('clipd', this._indicator);
        }
    }

    disable() {
        if (this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }
        if (this._keybindingActive) {
            Main.wm.removeKeybinding('toggle-shortcut');
            this._keybindingActive = false;
        }
        if (this._ownerChangedId) {
            global.display.get_selection().disconnect(this._ownerChangedId);
            this._ownerChangedId = 0;
        }
        if (this._ownBusId) {
            Gio.bus_unown_name(this._ownBusId);
            this._ownBusId = 0;
        }
        if (this._dbus) {
            this._dbus.unexport();
            this._dbus = null;
        }
        if (this._daemonWatchId) {
            Gio.bus_unwatch_name(this._daemonWatchId);
            this._daemonWatchId = 0;
        }
        this._daemonOwner = null;
        this._ownSource = null;
        this._settings = null;
        this._vkbd = null;
    }

    _requireDaemon(invocation) {
        if (!this._daemonOwner || invocation.get_sender() !== this._daemonOwner) {
            invocation.return_dbus_error(
                'io.github.duknd.Clipd.Error.Unauthorized',
                'Caller is not the active clipd daemon'
            );
            return false;
        }
        return true;
    }

    _runClipd(arg) {
        try {
            Gio.Subprocess.new(['clipd', arg], Gio.SubprocessFlags.NONE);
        } catch (e) {
            console.error(`clipd: failed to run ${arg}`, e);
        }
    }

    _onToggleShortcut(binding) {
        if (!GLib.find_program_in_path('clipd')) {
            if (this._keybindingActive) {
                Main.wm.removeKeybinding('toggle-shortcut');
                this._keybindingActive = false;
            }
            return;
        }
        try {
            // MetaKeyBinding.get_timestamp() only exists in newer Mutter (not GNOME 42).
            const ts = binding?.get_timestamp?.() ?? global.get_current_time();
            const ctx = global.create_app_launch_context(ts, -1);
            const appInfo = Gio.AppInfo.create_from_commandline(
                'clipd --toggle',
                'clipd',
                Gio.AppInfoCreateFlags.SUPPORTS_STARTUP_NOTIFICATION
            );
            appInfo.launch([], ctx);
        } catch (e) {
            console.error('clipd: failed to launch --toggle', e);
        }
    }

    ProtocolVersionAsync(_params, invocation) {
        if (!this._requireDaemon(invocation))
            return;
        invocation.return_value(new GLib.Variant('(u)', [PROTOCOL_VERSION]));
    }

    GetContentAsync([mime], invocation) {
        if (!this._requireDaemon(invocation))
            return;
        const limit = mime === 'image/png' ? MAX_IMAGE_BYTES : MAX_TEXT_BYTES;
        const stream = Gio.MemoryOutputStream.new_resizable();
        const cancellable = new Gio.Cancellable();
        const timeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, TRANSFER_TIMEOUT_MS, () => {
            cancellable.cancel();
            return GLib.SOURCE_REMOVE;
        });

        const sel = global.display.get_selection();
        sel.transfer_async(
            Meta.SelectionType.SELECTION_CLIPBOARD,
            mime,
            limit + 1,
            stream,
            cancellable,
            (_source, res) => {
                GLib.source_remove(timeoutId);
                try {
                    sel.transfer_finish(res);
                    stream.close(null);
                    const bytes = stream.steal_as_bytes();
                    if (bytes.get_size() > limit) {
                        invocation.return_dbus_error(
                            'io.github.duknd.Clipd.Error.TooLarge',
                            'Clipboard payload exceeds limit'
                        );
                        return;
                    }
                    invocation.return_value(
                        new GLib.Variant('(ay)', [bytes.toArray()])
                    );
                } catch (e) {
                    invocation.return_dbus_error(
                        'io.github.duknd.Clipd.Error.TransferFailed',
                        e.message || 'Clipboard transfer failed'
                    );
                }
            }
        );
    }

    SetContentAsync([mime, data], invocation) {
        if (!this._requireDaemon(invocation))
            return;
        const bytes = GLib.Bytes.new(data);
        this._ownSource = Meta.SelectionSourceMemory.new(mime, bytes);
        global.display
            .get_selection()
            .set_owner(Meta.SelectionType.SELECTION_CLIPBOARD, this._ownSource);
        this._lastSetMonoUs = GLib.get_monotonic_time();
        invocation.return_value(null);
    }

    CaptureTargetAsync(_params, invocation) {
        if (!this._requireDaemon(invocation))
            return;
        const win = global.display.get_focus_window();
        if (!win) {
            invocation.return_value(new GLib.Variant('(tsss)', [0, '', '', '']));
            return;
        }
        invocation.return_value(
            new GLib.Variant('(tsss)', [
                win.get_id(),
                win.get_wm_class() || '',
                win.get_wm_class_instance() || '',
                win.get_gtk_application_id() || '',
            ])
        );
    }

    PasteIntoAsync([windowId, key], invocation) {
        if (!this._requireDaemon(invocation))
            return;
        if (!['ctrl-v', 'ctrl-shift-v', 'shift-insert'].includes(key)) {
            invocation.return_dbus_error(
                'io.github.duknd.Clipd.Error.InvalidKey',
                'Unsupported paste key'
            );
            return;
        }
        const elapsedMs = (GLib.get_monotonic_time() - this._lastSetMonoUs) / 1000;
        if (elapsedMs > PASTE_WINDOW_MS) {
            invocation.return_dbus_error(
                'io.github.duknd.Clipd.Error.Expired',
                'PasteInto must follow SetContent within 2s'
            );
            return;
        }

        const targetWin = global
            .get_window_actors()
            .map(a => a.meta_window)
            .find(w => w && Number(w.get_id()) === Number(windowId));

        if (!targetWin) {
            invocation.return_dbus_error(
                'io.github.duknd.Clipd.Error.TargetMismatch',
                'Target window not found'
            );
            return;
        }

        const finishPaste = () => {
            try {
                this._emitPasteKey(key);
                invocation.return_value(null);
            } catch (e) {
                invocation.return_dbus_error(
                    'io.github.duknd.Clipd.Error.PasteFailed',
                    e.message || 'Virtual keyboard paste failed'
                );
            }
        };

        if (global.display.get_focus_window() === targetWin) {
            finishPaste();
            return;
        }

        let focusId = 0;
        let timeoutId = 0;
        const cleanup = () => {
            if (focusId) {
                global.display.disconnect(focusId);
                focusId = 0;
            }
            if (timeoutId) {
                GLib.source_remove(timeoutId);
                timeoutId = 0;
            }
        };
        let pasted = false;
        const pasteIfFocused = () => {
            if (pasted)
                return true;
            if (global.display.get_focus_window() !== targetWin)
                return false;
            pasted = true;
            cleanup();
            finishPaste();
            return true;
        };

        // Listen before activating: on Wayland the focus change, and its notify, can
        // happen synchronously inside activateWindow().
        focusId = global.display.connect('notify::focus-window', pasteIfFocused);
        timeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, FOCUS_TIMEOUT_MS, () => {
            timeoutId = 0;
            if (!pasteIfFocused()) {
                cleanup();
                invocation.return_dbus_error(
                    'io.github.duknd.Clipd.Error.TargetMismatch',
                    'Focus did not return to target window'
                );
            }
            return GLib.SOURCE_REMOVE;
        });
        Main.activateWindow(targetWin);
        pasteIfFocused();
    }

    _emitPasteKey(key) {
        if (!this._vkbd) {
            const backend =
                global.stage?.context?.get_backend?.() ?? Clutter.get_default_backend();
            const seat = backend.get_default_seat();
            this._vkbd = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        }
        const vkbd = this._vkbd;
        const now = Clutter.get_current_event_time() * 1000;

        const press = kv => vkbd.notify_keyval(now, kv, Clutter.KeyState.PRESSED);
        const release = kv => vkbd.notify_keyval(now, kv, Clutter.KeyState.RELEASED);

        if (key === 'ctrl-v') {
            press(Clutter.KEY_Control_L);
            press(Clutter.KEY_v);
            release(Clutter.KEY_v);
            release(Clutter.KEY_Control_L);
        } else if (key === 'ctrl-shift-v') {
            press(Clutter.KEY_Control_L);
            press(Clutter.KEY_Shift_L);
            press(Clutter.KEY_v);
            release(Clutter.KEY_v);
            release(Clutter.KEY_Shift_L);
            release(Clutter.KEY_Control_L);
        } else if (key === 'shift-insert') {
            press(Clutter.KEY_Shift_L);
            press(Clutter.KEY_Insert);
            release(Clutter.KEY_Insert);
            release(Clutter.KEY_Shift_L);
        }
    }
}
