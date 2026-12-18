//! Real mouse and keyboard for computer control, in physical pixels: XTest on X11, GNOME's remote input on Wayland (XTest
//! there reaches XWayland apps only, so it stays the fallback where GNOME's is missing).
//! Same commands, timings and refusals as Windows; every command validates its input again here.
use crate::keys::{codes_for, keysyms};
use crate::remote::Session;
use crate::x11::x;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ConnectionExt as _, Keycode, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, KEY_PRESS_EVENT,
    KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT,
};
use x11rb::protocol::xtest::ConnectionExt as _;

fn fake(kind: u8, detail: u8, px: i32, py: i32) {
    if let Some(x) = x() {
        let _ = x
            .conn
            .xtest_fake_input(kind, detail, 0, x.root, px as i16, py as i16, 0);
    }
}

fn flush() {
    if let Some(x) = x() {
        // A round trip, so the server has handled every event before the next step.
        let _ = x.conn.get_input_focus().map(|c| c.reply());
    }
}

/// GNOME's remote input when this is a Wayland session that has it.
fn remote() -> Option<Session> {
    crate::wayland::active().then(Session::open).flatten()
}

/// False when GNOME could not put the pointer there (a point on no monitor).
fn move_to(r: &Option<Session>, px: i32, py: i32) -> bool {
    match r {
        Some(s) => s.move_to(px as f64, py as f64),
        None => {
            fake(MOTION_NOTIFY_EVENT, 0, px, py);
            flush();
            true
        }
    }
}

/// Moves the real pointer in an eased glide the user can watch: 350-900 ms by distance.
pub fn glide(px: i32, py: i32) {
    let r = remote();
    let (sx, sy) = r
        .as_ref()
        .and_then(|_| crate::remote::last())
        .unwrap_or_else(crate::screen::cursor);
    let (dx, dy) = (px as f64 - sx, py as f64 - sy);
    let ms = (120.0 + (dx * dx + dy * dy).sqrt() * 0.2).clamp(150.0, 350.0); // seen, not slow (#77)
    let start = Instant::now();
    while (start.elapsed().as_millis() as f64) < ms {
        let t = start.elapsed().as_millis() as f64 / ms;
        let e = if t < 0.5 {
            4.0 * t * t * t
        } else {
            1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
        };
        let _ = move_to(&r, (sx + dx * e) as i32, (sy + dy * e) as i32);
        std::thread::sleep(Duration::from_millis(8));
    }
    let _ = move_to(&r, px, py);
}

pub fn click(px: i32, py: i32, right: bool, count: u32) {
    let r = remote();
    if !move_to(&r, px, py) {
        return; // never click wherever the pointer happens to be
    }
    std::thread::sleep(Duration::from_millis(40));
    let button = if right { 3 } else { 1 };
    for i in 0..count {
        if let Some(s) = &r {
            s.button(right, true);
            s.button(right, false);
        } else {
            fake(BUTTON_PRESS_EVENT, button, 0, 0);
            fake(BUTTON_RELEASE_EVENT, button, 0, 0);
            flush();
        }
        if i + 1 < count {
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

/// Positive `n` scrolls down (toward the user), as on Windows: X button 5 per notch, 4 for up.
pub fn scroll(n: i32) {
    if let Some(s) = remote() {
        return s.scroll(n);
    }
    let button = if n > 0 { 5 } else { 4 };
    for _ in 0..n.unsigned_abs() {
        fake(BUTTON_PRESS_EVENT, button, 0, 0);
        fake(BUTTON_RELEASE_EVENT, button, 0, 0);
    }
    flush();
}

/// The X keysym for a character: Latin-1 as is, everything else as a Unicode keysym; newline is Return.
fn char_keysym(c: char) -> Option<u32> {
    match c {
        '\r' => None,
        '\n' => Some(0xff0d),
        '\t' => Some(0xff09),
        c if (' '..='~').contains(&c) || ('\u{a0}'..='\u{ff}').contains(&c) => Some(c as u32),
        c => Some(0x0100_0000 + c as u32),
    }
}

/// A keycode with nothing on it, to put any character on for one press (the method xdotool uses).
fn spare_keycode() -> Option<Keycode> {
    let x = x()?;
    let setup = x.conn.setup();
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let r = x
        .conn
        .get_keyboard_mapping(min, max - min + 1)
        .ok()?
        .reply()
        .ok()?;
    let per = r.keysyms_per_keycode.max(1) as usize;
    r.keysyms
        .chunks(per)
        .enumerate()
        .rev()
        .find(|(_, syms)| syms.iter().all(|s| *s == 0))
        .map(|(i, _)| min + i as u8)
}

/// Types text as key presses, any script, never through the clipboard.
pub fn type_text(text: &str) {
    if let Some(s) = remote() {
        // GNOME finds the key and the Shift level for each keysym itself.
        // shortcut: GNOME drops characters that are not on the keyboard layout (é on a US layout), unlike Windows; add a
        // clipboard or input-method route if testers type such text with the agent.
        for sym in text.chars().filter_map(char_keysym) {
            s.key(sym, true);
            s.key(sym, false);
            std::thread::sleep(Duration::from_millis(12));
        }
        return;
    }
    let (Some(x), Some(spare)) = (x(), spare_keycode()) else {
        return;
    };
    for c in text.chars() {
        let Some(sym) = char_keysym(c) else { continue };
        // Both columns hold the character, so a held Shift or Caps Lock cannot change it.
        if x.conn
            .change_keyboard_mapping(1, spare, 2, &[sym, sym])
            .is_err()
        {
            break;
        }
        flush();
        fake(KEY_PRESS_EVENT, spare, 0, 0);
        fake(KEY_RELEASE_EVENT, spare, 0, 0);
        flush();
        // Apps re-read the mapping after each change; give them the time before the next one.
        std::thread::sleep(Duration::from_millis(12));
    }
    let _ = x.conn.change_keyboard_mapping(1, spare, 2, &[0, 0]);
    flush();
}

fn vk_of(key: &str) -> Option<u16> {
    Some(match key {
        "enter" => 0x0d,
        "tab" => 0x09,
        "escape" => 0x1b,
        "backspace" => 0x08,
        "delete" => 0x2e,
        "space" => 0x20,
        "win" => 0x5b,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        k if k.len() == 1
            && (k.as_bytes()[0].is_ascii_lowercase() || k.as_bytes()[0].is_ascii_digit()) =>
        {
            k.to_ascii_uppercase().as_bytes()[0] as u16
        }
        k => {
            let n: u16 = k
                .strip_prefix('f')?
                .parse()
                .ok()
                .filter(|n| (1..=12).contains(n))?;
            0x6f + n
        }
    })
}

/// The keys to press in order (modifiers first), after the same refusals as Windows.
fn combo_keys(combo: &str) -> Result<Vec<u16>, String> {
    if combo.contains("win") && combo != "win" && combo != "win+d" {
        return Err("That Windows-key shortcut is not allowed.".into());
    }
    if combo == "alt+f4" {
        return Err("Closing windows is not allowed.".into());
    }
    any_combo_keys(combo)
}

/// The keys of any shortcut in `user_combo` form; the Windows key is Super.
fn any_combo_keys(combo: &str) -> Result<Vec<u16>, String> {
    let parts: Vec<&str> = combo.split('+').collect();
    let key = parts.last().copied().unwrap_or("");
    let mut out = vec![];
    for m in &parts[..parts.len().saturating_sub(1)] {
        out.push(match *m {
            "ctrl" => 0x11,
            "alt" => 0x12,
            "shift" => 0x10,
            "win" => 0x5b,
            _ => return Err("Not a key combination Orbit presses.".into()),
        });
    }
    out.push(vk_of(key).ok_or("Not a key combination Orbit presses.")?);
    Ok(out)
}

pub fn press_key(combo: &str) -> Result<(), String> {
    press_vks(&combo_keys(combo)?)
}

/// Presses a shortcut the user set up for a ring action, Super-key ones included.
pub fn press_combo(combo: &str) -> Result<(), String> {
    press_vks(&any_combo_keys(combo)?)
}

fn press_vks(vks: &[u16]) -> Result<(), String> {
    if let Some(s) = remote() {
        let syms: Option<Vec<u32>> = vks.iter().map(|vk| keysyms(*vk).first().copied()).collect();
        let syms = syms.ok_or("That key is not on this keyboard layout.")?;
        for k in &syms {
            s.key(*k, true);
            std::thread::sleep(Duration::from_millis(20));
        }
        for k in syms.iter().rev() {
            s.key(*k, false);
        }
        return Ok(());
    }
    let codes: Option<Vec<Keycode>> = vks
        .iter()
        .map(|vk| codes_for(*vk).first().copied())
        .collect();
    let codes = codes.ok_or("That key is not on this keyboard layout.")?;
    debug_assert!(vks.iter().all(|vk| !keysyms(*vk).is_empty()));
    for c in &codes {
        fake(KEY_PRESS_EVENT, *c, 0, 0);
        flush();
        std::thread::sleep(Duration::from_millis(20));
    }
    for c in codes.iter().rev() {
        fake(KEY_RELEASE_EVENT, *c, 0, 0);
    }
    flush();
    Ok(())
}

/// The app in front: its program name, and whether Orbit may not look into it (another user's or root's process).
pub fn foreground() -> Option<(String, bool)> {
    let x = x()?;
    let win = x
        .root_cardinals("_NET_ACTIVE_WINDOW")?
        .first()
        .copied()
        .unwrap_or(0);
    if win == 0 {
        // A Wayland app has the keyboard: X11 knows nothing of it, the accessibility bus does.
        let pid = crate::wayland::active()
            .then(|| crate::uia::Uia.active_pid())
            .flatten();
        return Some(pid_program(pid));
    }
    let pid_atom = x.atom("_NET_WM_PID")?;
    let pid = x
        .conn
        .get_property(
            false,
            win,
            pid_atom,
            x11rb::protocol::xproto::AtomEnum::CARDINAL,
            0,
            1,
        )
        .ok()?
        .reply()
        .ok()?
        .value32()
        .and_then(|mut v| v.next());
    Some(pid_program(pid))
}

/// The program name of a process, and whether Orbit may not look into it (unknown, another user's or root's).
fn pid_program(pid: Option<u32>) -> (String, bool) {
    match pid.map(|p| std::fs::read_link(format!("/proc/{p}/exe"))) {
        Some(Ok(path)) => (program_name(&path), false),
        _ => (String::new(), true),
    }
}

fn program_name(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_virtual_codes() {
        assert_eq!(vk_of("enter"), Some(0x0d));
        assert_eq!(vk_of("a"), Some(0x41));
        assert_eq!(vk_of("f5"), Some(0x6f + 5));
        assert_eq!(vk_of("f13"), None);
        assert_eq!(vk_of("ab"), None);
        for k in [
            "enter",
            "tab",
            "escape",
            "backspace",
            "delete",
            "space",
            "up",
            "pagedown",
            "a",
            "7",
            "f12",
        ] {
            assert!(!keysyms(vk_of(k).unwrap()).is_empty(), "{k}");
        }
    }

    #[test]
    fn refused_combos_never_reach_the_keyboard() {
        assert!(press_key("alt+f4").is_err());
        assert!(press_key("win+r").is_err());
        assert!(press_key("super+a").is_err());
        assert_eq!(combo_keys("ctrl+shift+t"), Ok(vec![0x11, 0x10, 0x54]));
        assert_eq!(combo_keys("win+d"), Ok(vec![0x5b, 0x44]));
    }

    #[test]
    fn characters_become_keysyms() {
        assert_eq!(char_keysym('a'), Some(0x61));
        assert_eq!(char_keysym('é'), Some(0xe9));
        assert_eq!(char_keysym('ع'), Some(0x0100_0639));
        assert_eq!(char_keysym('\n'), Some(0xff0d));
        assert_eq!(char_keysym('\r'), None);
    }

    #[test]
    fn program_name_is_the_file_stem() {
        assert_eq!(
            program_name(std::path::Path::new("/usr/lib/firefox/firefox")),
            "firefox"
        );
        assert_eq!(
            program_name(std::path::Path::new("/usr/bin/gnome-text-editor")),
            "gnome-text-editor"
        );
    }
}
