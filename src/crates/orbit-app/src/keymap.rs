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
