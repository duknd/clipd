// SPDX-License-Identifier: GPL-3.0-or-later

//! wlroots `zwp_virtual_keyboard_v1` paste emitter on the shared Wayland connection.

use std::ffi::CString;
use std::io::Write;
use std::os::fd::{BorrowedFd, FromRawFd, OwnedFd};

use clipd_core::PasteKey;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Dispatch, QueueHandle};

use crate::backend::{BackendError, PasteOutcome};

pub mod proto {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::backend as wayland_backend;
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/virtual-keyboard-unstable-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("protocols/virtual-keyboard-unstable-v1.xml");
}

use proto::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use proto::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;

const XKB_KEYMAP_FORMAT_TEXT_V1: u32 = 1;
const MOD_SHIFT: u32 = 1;
const MOD_CTRL: u32 = 4;
const EVDEV_KEY_V: u32 = 47;
const EVDEV_KEY_INSERT: u32 = 110;
const KEY_STATE_RELEASED: u32 = 0;
const KEY_STATE_PRESSED: u32 = 1;

const MINIMAL_KEYMAP: &str = r#"xkb_keymap {
    xkb_keycodes "(clipd)" {
        minimum = 8;
        maximum = 255;
        <LCTL> = 37;
        <LFSH> = 50;
        <AB04> = 55;
        <INS>  = 118;
    };
    xkb_types "complete" {
        virtual_modifiers NumLock;
        type "ONE_LEVEL" { modifiers = none; };
        type "TWO_LEVEL" { modifiers = Shift; level_name[Level1] = "Base"; level_name[Level2] = "Shift"; map[Shift] = Level2; };
        type "ALPHABETIC" { modifiers = Shift+Lock; map[Shift] = Level2; map[Lock] = Level2; };
    };
    xkb_compatibility "complete" {
        interpret.repeat = False;
        interpret Control_L { action = SetMods(modifiers=Control); };
        interpret Shift_L { action = SetMods(modifiers=Shift); };
    };
    xkb_symbols "pc" {
        key <LCTL> { [ Control_L ] };
        key <LFSH> { [ Shift_L ] };
        key <AB04> { [ v, V ] };
        key <INS>  { [ Insert ] };
        modifier_map Control { <LCTL> };
        modifier_map Shift { <LFSH> };
    };
};
"#;

/// Emit synthetic paste keystrokes over `zwp_virtual_keyboard_v1` on the same Wayland connection.
pub fn paste_via_virtual_keyboard<D>(
    conn: &Connection,
    qh: &QueueHandle<D>,
    mgr: &ZwpVirtualKeyboardManagerV1,
    seat: &WlSeat,
    key: PasteKey,
) -> Result<PasteOutcome, BackendError>
where
    D: Dispatch<ZwpVirtualKeyboardV1, ()> + 'static,
{
    let vkbd = mgr.create_virtual_keyboard(seat, qh, ());
    let (fd, size) = create_keymap_memfd(MINIMAL_KEYMAP.as_bytes())?;
    // SAFETY: `fd` stays open until `vkbd.keymap` serializes it onto the Wayland socket.
    let borrowed = unsafe { BorrowedFd::borrow_raw(std::os::fd::AsRawFd::as_raw_fd(&fd)) };
    vkbd.keymap(XKB_KEYMAP_FORMAT_TEXT_V1, borrowed, size);

    match key {
        PasteKey::CtrlV => {
            vkbd.modifiers(MOD_CTRL, 0, 0, 0);
            vkbd.key(0, EVDEV_KEY_V, KEY_STATE_PRESSED);
            vkbd.key(0, EVDEV_KEY_V, KEY_STATE_RELEASED);
            vkbd.modifiers(0, 0, 0, 0);
        }
        PasteKey::CtrlShiftV => {
            vkbd.modifiers(MOD_CTRL | MOD_SHIFT, 0, 0, 0);
            vkbd.key(0, EVDEV_KEY_V, KEY_STATE_PRESSED);
            vkbd.key(0, EVDEV_KEY_V, KEY_STATE_RELEASED);
            vkbd.modifiers(0, 0, 0, 0);
        }
        PasteKey::ShiftInsert => {
            vkbd.modifiers(MOD_SHIFT, 0, 0, 0);
            vkbd.key(0, EVDEV_KEY_INSERT, KEY_STATE_PRESSED);
            vkbd.key(0, EVDEV_KEY_INSERT, KEY_STATE_RELEASED);
            vkbd.modifiers(0, 0, 0, 0);
        }
    }

    let _ = conn.flush();
    vkbd.destroy();
    Ok(PasteOutcome::Done)
}

fn create_keymap_memfd(bytes: &[u8]) -> Result<(OwnedFd, u32), BackendError> {
    let name = CString::new("clipd-xkb").expect("valid cstr");
    // SAFETY: `memfd_create` returns a new anonymous file descriptor or -1 on error.
    let raw = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
    if raw < 0 {
        return Err(BackendError::Io(std::io::Error::last_os_error()));
    }
    // SAFETY: `raw` is a newly created valid fd owned by us.
    let mut file = unsafe { std::fs::File::from_raw_fd(raw) };
    file.write_all(bytes)?;
    let size = u32::try_from(bytes.len())
        .map_err(|_| BackendError::Protocol("keymap too large".into()))?;
    Ok((OwnedFd::from(file), size))
}
