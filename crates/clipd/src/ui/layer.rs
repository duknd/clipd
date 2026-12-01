// SPDX-License-Identifier: GPL-3.0-or-later

//! Optional Wayland `gtk4-layer-shell` integration for KDE/wlroots popups.

use gtk4::ApplicationWindow;

/// Configure `window` as an overlay layer-shell surface when supported by the compositor.
/// Returns `true` if layer-shell was activated.
pub fn try_configure_layer_shell(window: &ApplicationWindow) -> bool {
    #[cfg(feature = "layer-shell")]
    {
        use gtk4::glib::translate::ToGlibPtr;
        use gtk4::prelude::Cast;

        #[link(name = "gtk4-layer-shell")]
        extern "C" {
            fn gtk_layer_is_supported() -> i32;
            fn gtk_layer_init_for_window(window: *mut gtk4::ffi::GtkWindow);
            fn gtk_layer_set_layer(window: *mut gtk4::ffi::GtkWindow, layer: i32);
            fn gtk_layer_set_keyboard_mode(window: *mut gtk4::ffi::GtkWindow, mode: i32);
        }

        const LAYER_OVERLAY: i32 = 3;
        const KEYBOARD_MODE_EXCLUSIVE: i32 = 1;

        // SAFETY: `gtk_layer_*` symbols are linked from `libgtk4-layer-shell` when the
        // `layer-shell` feature is enabled and `window` is a valid GtkWindow pointer.
        unsafe {
            if gtk_layer_is_supported() == 0 {
                return false;
            }
            let gtk_win: &gtk4::Window = window.upcast_ref();
            let ptr: *mut gtk4::ffi::GtkWindow = gtk_win.to_glib_none().0;
            gtk_layer_init_for_window(ptr);
            gtk_layer_set_layer(ptr, LAYER_OVERLAY);
            gtk_layer_set_keyboard_mode(ptr, KEYBOARD_MODE_EXCLUSIVE);
            true
        }
    }

    #[cfg(not(feature = "layer-shell"))]
    {
        let _ = window;
        false
    }
}
