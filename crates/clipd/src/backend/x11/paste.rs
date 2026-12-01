// SPDX-License-Identifier: GPL-3.0-or-later

//! XTest synthetic paste keystrokes with target-window verification.

use clipd_core::PasteKey;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, ConnectionExt, Keycode, Window, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
};
use x11rb::protocol::xtest::ConnectionExt as XTestExt;

use crate::backend::{BackendError, PasteOutcome, Target};

use super::target::is_target_focused;

const XK_CONTROL_L: u32 = 0xffe3;
const XK_SHIFT_L: u32 = 0xffe1;
const XK_INSERT: u32 = 0xff63;
const XK_V_LOWER: u32 = 0x0076;
const XK_V_UPPER: u32 = 0x0056;

/// Verify the target window still has focus, then emit synthetic paste keys via XTest.
pub fn send_paste<C: Connection>(
    conn: &C,
    root: Window,
    net_active_window: Atom,
    target: &Target,
    key: PasteKey,
) -> Result<PasteOutcome, BackendError> {
    if !is_target_focused(conn, root, net_active_window, target) {
        return Ok(PasteOutcome::TargetMismatch);
    }

    let setup = conn.setup();
    let min_kc = setup.min_keycode;
    let max_kc = setup.max_keycode;
    let count = max_kc.saturating_sub(min_kc).saturating_add(1);

    let mapping = conn
        .get_keyboard_mapping(min_kc, count)
        .map_err(|e| BackendError::Protocol(e.to_string()))?
        .reply()
        .map_err(|e| BackendError::Protocol(e.to_string()))?;

    let ctrl_kc = find_keycode(
        min_kc,
        mapping.keysyms_per_keycode,
        &mapping.keysyms,
        &[XK_CONTROL_L],
    )
    .ok_or_else(|| BackendError::Protocol("missing Control_L keycode".into()))?;
    let shift_kc = find_keycode(
        min_kc,
        mapping.keysyms_per_keycode,
        &mapping.keysyms,
        &[XK_SHIFT_L],
    )
    .ok_or_else(|| BackendError::Protocol("missing Shift_L keycode".into()))?;

    match key {
        PasteKey::CtrlV => {
            let v_kc = find_keycode(
                min_kc,
                mapping.keysyms_per_keycode,
                &mapping.keysyms,
                &[XK_V_LOWER, XK_V_UPPER],
            )
            .ok_or_else(|| BackendError::Protocol("missing 'v' keycode".into()))?;
            press_combo(conn, &[ctrl_kc], v_kc)?;
        }
        PasteKey::CtrlShiftV => {
            let v_kc = find_keycode(
                min_kc,
                mapping.keysyms_per_keycode,
                &mapping.keysyms,
                &[XK_V_LOWER, XK_V_UPPER],
            )
            .ok_or_else(|| BackendError::Protocol("missing 'v' keycode".into()))?;
            press_combo(conn, &[ctrl_kc, shift_kc], v_kc)?;
        }
        PasteKey::ShiftInsert => {
            let ins_kc = find_keycode(
                min_kc,
                mapping.keysyms_per_keycode,
                &mapping.keysyms,
                &[XK_INSERT],
            )
            .ok_or_else(|| BackendError::Protocol("missing Insert keycode".into()))?;
            press_combo(conn, &[shift_kc], ins_kc)?;
        }
    }

    conn.flush()
        .map_err(|e| BackendError::Protocol(e.to_string()))?;
    Ok(PasteOutcome::Done)
}

fn press_combo<C: Connection>(
    conn: &C,
    modifiers: &[Keycode],
    key: Keycode,
) -> Result<(), BackendError> {
    for &m in modifiers {
        fake_key(conn, KEY_PRESS_EVENT, m)?;
    }
    fake_key(conn, KEY_PRESS_EVENT, key)?;
    fake_key(conn, KEY_RELEASE_EVENT, key)?;
    for &m in modifiers.iter().rev() {
        fake_key(conn, KEY_RELEASE_EVENT, m)?;
    }
    Ok(())
}

fn fake_key<C: Connection>(conn: &C, event_type: u8, keycode: Keycode) -> Result<(), BackendError> {
    conn.xtest_fake_input(event_type, keycode, 0, x11rb::NONE, 0, 0, 0)
        .map_err(|e| BackendError::Protocol(e.to_string()))?;
    Ok(())
}

fn find_keycode(
    min_kc: Keycode,
    syms_per_kc: u8,
    keysyms: &[u32],
    candidates: &[u32],
) -> Option<Keycode> {
    let stride = syms_per_kc as usize;
    if stride == 0 {
        return None;
    }
    for (idx, chunk) in keysyms.chunks_exact(stride).enumerate() {
        if chunk.iter().any(|sym| candidates.contains(sym)) {
            return Some(min_kc.saturating_add(idx as u8));
        }
    }
    None
}
