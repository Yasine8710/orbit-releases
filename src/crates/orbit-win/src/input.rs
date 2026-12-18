//! Real mouse and keyboard for computer control, in physical pixels. Ported from the agent's PowerShell input helper.
//! Every command validates its input again here; the model's words never reach a shell.
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, POINT};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, SetCursorPos,
};

fn key_event(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn mouse_event(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                mouseData: data as u32,
                ..Default::default()
            },
        },
    }
}

fn send(events: &[INPUT]) {
    if events.is_empty() {
        return;
    }
    // SAFETY: slice of fully initialised INPUT structs.
    unsafe { SendInput(events, std::mem::size_of::<INPUT>() as i32) };
}

/// Moves the real pointer in an eased glide the user can watch: 350-900 ms by distance.
pub fn glide(x: i32, y: i32) {
    let mut p = POINT::default();
    // SAFETY: writes into a local POINT.
    let _ = unsafe { GetCursorPos(&mut p) };
    let (dx, dy) = ((x - p.x) as f64, (y - p.y) as f64);
    let ms = (120.0 + (dx * dx + dy * dy).sqrt() * 0.2).clamp(150.0, 350.0); // seen, not slow (#77)
    let start = Instant::now();
    while (start.elapsed().as_millis() as f64) < ms {
        let t = start.elapsed().as_millis() as f64 / ms;
        let e = if t < 0.5 {
            4.0 * t * t * t
        } else {
            1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
        };
        // SAFETY: moves the pointer; no memory is touched.
        let _ = unsafe { SetCursorPos((p.x as f64 + dx * e) as i32, (p.y as f64 + dy * e) as i32) };
        std::thread::sleep(Duration::from_millis(8));
    }
    // SAFETY: as above.
    let _ = unsafe { SetCursorPos(x, y) };
}

pub fn click(x: i32, y: i32, right: bool, count: u32) {
    // SAFETY: moves the pointer; no memory is touched.
    let _ = unsafe { SetCursorPos(x, y) };
    std::thread::sleep(Duration::from_millis(40));
    let (down, up) = if right {
        (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
    } else {
        (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
    };
    for i in 0..count {
        send(&[mouse_event(down, 0), mouse_event(up, 0)]);
        if i + 1 < count {
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

/// Mouse wheel; positive scrolls down.
pub fn scroll(n: i32) {
    send(&[mouse_event(MOUSEEVENTF_WHEEL, -120 * n)]);
}

/// Unicode text, one key-down and key-up per UTF-16 unit; a newline is the Enter key, a carriage return is dropped.
pub fn type_text(text: &str) {
    let mut events = vec![];
    for u in text.encode_utf16() {
        if u == 0x0d {
            continue;
        }
        if u == 0x0a {
            events.push(key_event(VK_RETURN.0, 0, KEYBD_EVENT_FLAGS(0)));
            events.push(key_event(VK_RETURN.0, 0, KEYEVENTF_KEYUP));
        } else {
            events.push(key_event(0, u, KEYEVENTF_UNICODE));
            events.push(key_event(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
        }
    }
    for chunk in events.chunks(200) {
        send(chunk);
        std::thread::sleep(Duration::from_millis(5));
    }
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

/// Presses a combo that `orbit_core::agent::normalize_combo` accepted, e.g. "ctrl+t". Returns the reason when it will not.
pub fn press_key(combo: &str) -> Result<(), String> {
    if combo.contains("win") && combo != "win" && combo != "win+d" {
        return Err("That Windows-key shortcut is not allowed.".into());
    }
    if combo == "alt+f4" {
        return Err("Closing windows is not allowed.".into());
    }
    press_combo(combo)
}

/// Presses a shortcut the user set up for a ring action (`orbit_core::agent::user_combo` form), Windows-key ones included.
pub fn press_combo(combo: &str) -> Result<(), String> {
    let parts: Vec<&str> = combo.split('+').collect();
    let key = parts.last().copied().unwrap_or("");
    let mods = &parts[..parts.len().saturating_sub(1)];
    let vk = vk_of(key).ok_or("Not a key combination Orbit presses.")?;
    let mod_vk = |m: &str| match m {
        "ctrl" => Some(0x11u16),
        "alt" => Some(0x12),
        "shift" => Some(0x10),
        "win" => Some(0x5b),
        _ => None,
    };
    let mvks: Option<Vec<u16>> = mods.iter().map(|m| mod_vk(m)).collect();
    let mvks = mvks.ok_or("Not a key combination Orbit presses.")?;
    let extended = matches!(
        key,
        "up" | "down"
            | "left"
            | "right"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
            | "delete"
            | "win"
    );
    let flags = if extended {
        KEYEVENTF_EXTENDEDKEY
    } else {
        KEYBD_EVENT_FLAGS(0)
    };
    let mflags = |m: u16| {
        if m == 0x5b {
            KEYEVENTF_EXTENDEDKEY
        } else {
            KEYBD_EVENT_FLAGS(0)
        }
    };
    let down: Vec<INPUT> = mvks.iter().map(|m| key_event(*m, 0, mflags(*m))).collect();
    let up: Vec<INPUT> = mvks
        .iter()
        .rev()
        .map(|m| key_event(*m, 0, mflags(*m) | KEYEVENTF_KEYUP))
        .collect();
    // The Windows key needs a moment held before its letter counts.
    let pause = || {
        if mvks.contains(&0x5b) {
            std::thread::sleep(Duration::from_millis(40));
        }
    };
    send(&down);
    pause();
    send(&[
        key_event(vk, 0, flags),
        key_event(vk, 0, flags | KEYEVENTF_KEYUP),
    ]);
    pause();
    send(&up);
    Ok(())
}

/// The app in front: its process name, and whether Orbit may not look into it (elevated or protected).
pub fn foreground() -> Option<(String, bool)> {
    // SAFETY: queries on handles the OS returned; the process handle is closed before returning.
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() {
            return Some((String::new(), true));
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let unreadable = match OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid)
        {
            Ok(p) => {
                let _ = CloseHandle(p);
                false
            }
            Err(_) => true,
        };
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return Some((String::new(), true));
        };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            p,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(p);
        if !ok {
            return Some((String::new(), true));
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let name = std::path::Path::new(&path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Some((name, unreadable))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_virtual_codes() {
        assert_eq!(vk_of("enter"), Some(0x0d));
        assert_eq!(vk_of("a"), Some(0x41));
        assert_eq!(vk_of("7"), Some(0x37));
        assert_eq!(vk_of("f5"), Some(0x6f + 5));
        assert_eq!(vk_of("f13"), None);
        assert_eq!(vk_of("ab"), None);
    }

    #[test]
    fn refused_combos_never_reach_the_keyboard() {
        assert!(press_key("alt+f4").is_err());
        assert!(press_key("win+r").is_err());
        assert!(press_key("super+a").is_err());
    }

    #[test]
    fn the_foreground_app_can_be_read() {
        // A console session always has one; the value only needs to be well formed.
        if let Some((name, _)) = foreground() {
            assert!(!name.contains('\\'));
        }
    }
}
