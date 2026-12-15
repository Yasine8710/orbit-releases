//! Key sending and key state on X11 (Wayland: #35, #37). Shortcut specs from `orbit-core` hold Windows virtual-key codes;
//! they are mapped here to X keysyms and then to the keycodes of the current keyboard layout.
use crate::x11::x;
use std::collections::HashMap;
use std::sync::OnceLock;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask, Keycode};
use x11rb::protocol::xtest::ConnectionExt as _;

/// The X keysyms for a Windows virtual-key code (left and right variants for modifiers). Empty for an unmapped code.
pub(crate) fn keysyms(vk: u16) -> &'static [u32] {
    const LETTERS: [u32; 26] = {
        let mut a = [0u32; 26];
        let mut i = 0;
        while i < 26 {
            a[i] = 0x61 + i as u32; // XK_a..XK_z
            i += 1;
        }
        a
    };
    const DIGITS: [u32; 10] = [0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39];
    const F: [u32; 24] = {
        let mut a = [0u32; 24];
        let mut i = 0;
        while i < 24 {
            a[i] = 0xffbe + i as u32; // XK_F1..XK_F24
            i += 1;
        }
        a
    };
    match vk {
        0x41..=0x5a => std::slice::from_ref(&LETTERS[(vk - 0x41) as usize]),
        0x30..=0x39 => std::slice::from_ref(&DIGITS[(vk - 0x30) as usize]),
        0x70..=0x87 => std::slice::from_ref(&F[(vk - 0x70) as usize]),
        0x10 => &[0xffe1, 0xffe2],         // Shift_L, Shift_R
        0x11 => &[0xffe3, 0xffe4],         // Control_L, Control_R
        0x12 => &[0xffe9, 0xffea, 0xfe03], // Alt_L, Alt_R, AltGr (Ctrl+Alt on Windows)
        0x5b | 0x5c => &[0xffeb, 0xffec],  // Super_L, Super_R
        0x20 => &[0x20],
        0x0d => &[0xff0d], // Return
        0x1b => &[0xff1b], // Escape
        0x09 => &[0xff09],
        0x08 => &[0xff08],
        0x2e => &[0xffff],
        0x2d => &[0xff63],
        0x24 => &[0xff50],
        0x23 => &[0xff57],
        0x21 => &[0xff55],
        0x22 => &[0xff56],
        0x26 => &[0xff52],
        0x28 => &[0xff54],
        0x25 => &[0xff51],
        0x27 => &[0xff53],
        0xc0 => &[0x60],
        0xbd => &[0x2d],
        0xbb => &[0x3d],
        0xdb => &[0x5b],
        0xdd => &[0x5d],
        0xdc => &[0x5c],
        0xba => &[0x3b],
        0xde => &[0x27],
        0xbc => &[0x2c],
        0xbe => &[0x2e],
        0xbf => &[0x2f],
        _ => &[],
    }
}

/// keysym -> keycodes of the layout at start. shortcut: a layout switch while Orbit runs keeps the old map; letters,
/// digits and modifiers sit on the same keys in common layouts, so restart Orbit only for exotic switches.
pub(crate) fn keycodes() -> &'static HashMap<u32, Vec<Keycode>> {
    static MAP: OnceLock<HashMap<u32, Vec<Keycode>>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut map: HashMap<u32, Vec<Keycode>> = HashMap::new();
        let Some(x) = x() else { return map };
        let setup = x.conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let Some(r) = x
            .conn
            .get_keyboard_mapping(min, max - min + 1)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return map;
        };
        let per = r.keysyms_per_keycode.max(1) as usize;
        for (i, syms) in r.keysyms.chunks(per).enumerate() {
            for &s in syms.iter().filter(|s| **s != 0) {
                // Lowercase letters also appear as uppercase in the shifted column: both point at the same key.
                let s = if (0x41..=0x5a).contains(&s) {
                    s + 0x20
                } else {
                    s
                };
                let codes = map.entry(s).or_default();
                let code = min + i as u8;
                if !codes.contains(&code) {
                    codes.push(code);
                }
            }
        }
        map
    })
}

pub(crate) fn codes_for(vk: u16) -> Vec<Keycode> {
    let map = keycodes();
    keysyms(vk)
        .iter()
        .flat_map(|s| map.get(s).into_iter().flatten().copied())
        .collect()
}

/// The keys down right now, as a 256-bit keycode map. None without X.
fn keymap() -> Option<[u8; 32]> {
    let x = x()?;
    Some(x.conn.query_keymap().ok()?.reply().ok()?.keys)
}

fn down_in(map: &[u8; 32], code: Keycode) -> bool {
    map[(code / 8) as usize] & (1 << (code % 8)) != 0
}

pub fn is_down(vk: u16) -> bool {
    keymap().is_some_and(|m| codes_for(vk).into_iter().any(|c| down_in(&m, c)))
}

/// True only if every key group has at least one key down. A group is a list of alternatives
/// (for example left or right Ctrl). An empty spec reads as "not held", so a push-to-talk recording ends.
pub fn held(groups: &[&[u16]]) -> bool {
    let Some(m) = keymap() else { return false };
    !groups.is_empty()
        && groups.iter().all(|g| {
            g.iter()
                .any(|vk| codes_for(*vk).into_iter().any(|c| down_in(&m, c)))
        })
}

fn fake(code: Keycode, press: bool) {
    if let Some(x) = x() {
        let kind = if press {
            x11rb::protocol::xproto::KEY_PRESS_EVENT
        } else {
            x11rb::protocol::xproto::KEY_RELEASE_EVENT
        };
        let _ = x.conn.xtest_fake_input(kind, code, 0, x.root, 0, 0, 0);
    }
}

/// Sends Ctrl+key, with Shift too when `shift`. Alt and Shift are released first, but only if still held (the shortcut that opened Orbit may still be
/// down), as on Windows.
fn send_ctrl(vk: u16, shift: bool) {
    let Some(x) = x() else { return };
    let map = keymap().unwrap_or([0; 32]);
    for m in [0x12u16, 0x10] {
        for c in codes_for(m) {
            if down_in(&map, c) {
                fake(c, false);
            }
        }
    }
    let (Some(&ctrl), Some(&key)) = (codes_for(0x11).first(), codes_for(vk).first()) else {
        return;
    };
    let shift = codes_for(0x10).first().copied().filter(|_| shift);
    fake(ctrl, true);
    shift.iter().for_each(|c| fake(*c, true));
    fake(key, true);
    fake(key, false);
    shift.iter().for_each(|c| fake(*c, false));
    fake(ctrl, false);
    let _ = x.conn.flush();
}

pub fn send_copy() {
    send_ctrl(0x43, false);
}

/// Ctrl+V; terminals paste with Ctrl+Shift+V (there Ctrl+V quotes the next key).
pub fn send_paste() {
    send_ctrl(0x56, crate::capture::front_is_terminal());
}

/// The window that has focus now (`_NET_ACTIVE_WINDOW`), so it can be given focus back later. 0 if unknown.
pub fn grab_foreground() -> isize {
    x().and_then(|x| x.root_cardinals("_NET_ACTIVE_WINDOW"))
        .and_then(|v| v.first().copied())
        .unwrap_or(0) as isize
}

/// Asks the window manager to activate the window again (source 2: a pager, which window managers obey).
pub fn restore_foreground(window: isize) {
    let (Some(x), Ok(w)) = (x(), u32::try_from(window)) else {
        return;
    };
    if w == 0 {
        return;
    }
    let Some(atom) = x.atom("_NET_ACTIVE_WINDOW") else {
        return;
    };
    let ev = ClientMessageEvent::new(32, w, atom, [2u32, 0, 0, 0, 0]);
    let _ = x.conn.send_event(
        false,
        x.root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        ev,
    );
    let _ = x.conn.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_codes_map_to_x_keysyms() {
        assert_eq!(keysyms(0x43), &[0x63]); // C -> XK_c
        assert_eq!(keysyms(0x5a), &[0x7a]); // Z -> XK_z
        assert_eq!(keysyms(0x37), &[0x37]); // 7
        assert_eq!(keysyms(0x70), &[0xffbe]); // F1
        assert_eq!(keysyms(0x87), &[0xffd5]); // F24
        assert_eq!(keysyms(0x11), &[0xffe3, 0xffe4]);
        assert!(keysyms(0x07).is_empty());
        // Every code orbit-core can produce has a mapping.
        for k in [
            "Space",
            "Tab",
            "Backspace",
            "Delete",
            "Insert",
            "Home",
            "End",
            "PageUp",
            "PageDown",
            "Up",
            "Down",
            "Left",
            "Right",
            "`",
            "-",
            "=",
            "[",
            "]",
            "\\",
            ";",
            "'",
            ",",
            ".",
            "/",
        ] {
            let spec = orbit_core::voice::held_spec(&format!("Control+Alt+{k}")).unwrap();
            assert!(
                spec.iter()
                    .all(|g| g.iter().all(|vk| !keysyms(*vk).is_empty())),
                "{k}"
            );
        }
    }

    #[test]
    fn keymap_bits() {
        let mut m = [0u8; 32];
        m[37 / 8] |= 1 << (37 % 8);
        assert!(down_in(&m, 37) && !down_in(&m, 38));
    }
}
