//! Orbit accelerator strings ("Control+Alt+Space") to global hotkeys.
use global_hotkey::hotkey::{Code, HotKey, Modifiers};

fn code(key: &str) -> Option<Code> {
    use Code::*;
    const LETTERS: [Code; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [Code; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    const FKEYS: [Code; 24] = [
        F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, F13, F14, F15, F16, F17, F18, F19, F20,
        F21, F22, F23, F24,
    ];
    let b = key.as_bytes();
    if b.len() == 1 {
        let c = b[0];
        if c.is_ascii_uppercase() {
            return Some(LETTERS[(c - b'A') as usize]);
        }
        if c.is_ascii_digit() {
            return Some(DIGITS[(c - b'0') as usize]);
        }
    }
    if let Some(n) = key.strip_prefix('F').and_then(|n| n.parse::<usize>().ok()) {
        return FKEYS.get(n.wrapping_sub(1)).copied();
    }
    Some(match key {
        "Space" => Space,
        "Tab" => Tab,
        "Backspace" => Backspace,
        "Delete" => Delete,
        "Insert" => Insert,
        "Home" => Home,
        "End" => End,
        "PageUp" => PageUp,
        "PageDown" => PageDown,
        "Up" => ArrowUp,
        "Down" => ArrowDown,
        "Left" => ArrowLeft,
        "Right" => ArrowRight,
        "Enter" => Enter,
        "Escape" => Escape,
        "`" => Backquote,
        "-" => Minus,
        "=" => Equal,
        "[" => BracketLeft,
        "]" => BracketRight,
        ";" => Semicolon,
        "'" => Quote,
        "," => Comma,
        "." => Period,
        "/" => Slash,
        "\\" => Backslash,
        _ => return None,
    })
}

/// X11 modifier bits and keysym of a hotkey, for the Linux shortcut grab.
#[cfg(target_os = "linux")]
pub fn x11(h: &HotKey) -> Option<(u16, u32)> {
    use Code::*;
    let s = h.key.to_string(); // "KeyA", "Digit1", "F5"
    let keysym = if let Some(c) = s.strip_prefix("Key").filter(|c| c.len() == 1) {
        c.to_ascii_lowercase().as_bytes()[0] as u32
    } else if let Some(d) = s.strip_prefix("Digit").filter(|d| d.len() == 1) {
        d.as_bytes()[0] as u32
    } else if let Some(n) = s.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        0xffbd + n
    } else {
        match h.key {
            Space => 0x20,
            Tab => 0xff09,
            Backspace => 0xff08,
            Delete => 0xffff,
            Insert => 0xff63,
            Home => 0xff50,
            End => 0xff57,
            PageUp => 0xff55,
            PageDown => 0xff56,
            ArrowUp => 0xff52,
            ArrowDown => 0xff54,
            ArrowLeft => 0xff51,
            ArrowRight => 0xff53,
            Enter => 0xff0d,
            Escape => 0xff1b,
            Backquote => 0x60,
            Minus => 0x2d,
            Equal => 0x3d,
            BracketLeft => 0x5b,
            BracketRight => 0x5d,
            Semicolon => 0x3b,
            Quote => 0x27,
            Comma => 0x2c,
            Period => 0x2e,
            Slash => 0x2f,
            Backslash => 0x5c,
            _ => return None,
        }
    };
    let m = h.mods;
    let mods = [
        (Modifiers::SHIFT, 1),
        (Modifiers::CONTROL, 4),
        (Modifiers::ALT, 8),
        (Modifiers::META, 64),
    ]
    .iter()
    .filter(|(f, _)| m.contains(*f))
    .fold(0u16, |a, (_, b)| a | b);
    Some((mods, keysym))
}

/// A hotkey for an accelerator string, or for a bare key such as "Enter" or "1".
pub fn parse(accel: &str) -> Option<HotKey> {
    let mut parts: Vec<&str> = accel.split('+').collect();
    let key = code(parts.pop()?)?;
    let mut mods = Modifiers::empty();
    for m in parts {
        mods |= match m {
            "Control" | "Ctrl" => Modifiers::CONTROL,
            "Alt" => Modifiers::ALT,
            "Shift" => Modifiers::SHIFT,
            "Super" | "Meta" => Modifiers::META,
            _ => return None,
        };
    }
    Some(HotKey::new(
        if mods.is_empty() { None } else { Some(mods) },
        key,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_orbit_defaults() {
        for a in [
            "Control+Alt+Space",
            "Control+Alt+R",
            "Alt+Q",
            "Control+Alt+Shift+M",
            "F9",
            "Control+F24",
        ] {
            assert!(parse(a).is_some(), "{a}");
        }
    }

    #[test]
    fn parses_menu_keys() {
        for a in ["Up", "Down", "Left", "Right", "Enter", "Escape", "1", "9"] {
            assert!(parse(a).is_some(), "{a}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn maps_to_x11_keysyms() {
        assert_eq!(
            x11(&parse("Control+Alt+Space").unwrap()),
            Some((4 | 8, 0x20))
        );
        assert_eq!(x11(&parse("Alt+Q").unwrap()), Some((8, 0x71)));
        assert_eq!(x11(&parse("1").unwrap()), Some((0, 0x31)));
        assert_eq!(x11(&parse("F5").unwrap()), Some((0, 0xffc2)));
        assert_eq!(x11(&parse("Shift+Escape").unwrap()), Some((1, 0xff1b)));
        assert_eq!(x11(&parse("Up").unwrap()), Some((0, 0xff52)));
    }

    #[test]
    fn rejects_unknown() {
        assert!(parse("Control+Foo").is_none());
        assert!(parse("Hyper+A").is_none());
        assert!(parse("F25").is_none());
    }

    #[test]
    fn same_chord_gives_same_id() {
        assert_eq!(
            parse("Control+Alt+Space").unwrap().id(),
            parse("Ctrl+Alt+Space").unwrap().id()
        );
    }
}
