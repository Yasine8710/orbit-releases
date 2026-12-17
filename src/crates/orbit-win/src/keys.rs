//! Key sending and key state. Ported from the key helper script of Orbit 0.0.18.
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorInfo, GetForegroundWindow, GetWindowThreadProcessId, LoadCursorW, SetForegroundWindow,
    CURSORINFO, CURSOR_SHOWING, IDC_IBEAM,
};

fn input(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                ..Default::default()
            },
        },
    }
}

fn send(events: &[INPUT]) {
    // SAFETY: slice of fully initialised INPUT structs.
    unsafe { SendInput(events, std::mem::size_of::<INPUT>() as i32) };
}

pub fn is_down(vk: u16) -> bool {
    // SAFETY: reads key state only.
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

const VK_ALT: u16 = 0x12;
const VK_SHIFT_: u16 = 0x10;
const VK_CTRL: u16 = 0x11;

/// Sends Ctrl+`vk`. Alt and Shift are released first, but only if still held: an Alt key-up with no
/// key-down opens KeyTips and swallows Ctrl+C (Notepad), so a dummy key (0xE8) is sent around it.
fn send_ctrl(vk: u16) {
    if is_down(VK_ALT) {
        send(&[input(0xE8, false), input(0xE8, true), input(VK_ALT, true)]);
    }
    if is_down(VK_SHIFT_) {
        send(&[input(VK_SHIFT_, true)]);
    }
    send(&[
        input(VK_CTRL, false),
        input(vk, false),
        input(vk, true),
        input(VK_CTRL, true),
    ]);
}

pub fn send_copy() {
    send_ctrl(0x43);
}

pub fn send_paste() {
    send_ctrl(0x56);
}

/// True only if every key group has at least one key down. A group is a list of alternatives
/// (for example left or right Ctrl). An empty spec reads as "not held", so a push-to-talk recording ends.
pub fn held(groups: &[&[u16]]) -> bool {
    !groups.is_empty() && groups.iter().all(|g| g.iter().any(|k| is_down(*k)))
}

/// The window that has focus now, so it can be given focus back later.
pub fn grab_foreground() -> isize {
    // SAFETY: returns a window handle; it is only compared or passed back to the OS.
    unsafe { GetForegroundWindow().0 as isize }
}

pub fn restore_foreground(hwnd: isize) {
    if hwnd != 0 {
        // SAFETY: the handle came from GetForegroundWindow; a stale handle just makes the call fail.
        let _ = unsafe { SetForegroundWindow(HWND(hwnd as _)) };
    }
}

/// True when the active foreground window belongs to this Orbit process.
pub fn foreground_is_self() -> bool {
    // SAFETY: reads foreground HWND and its owning PID; no memory is modified.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid != 0 && pid == GetCurrentProcessId()
    }
}

/// Sends a harmless dummy key while Alt is held so releasing Alt does not activate the app's menu bar / KeyTips.
pub fn cancel_alt_menu() {
    if is_down(VK_ALT) {
        send(&[input(0xE8, false), input(0xE8, true)]);
    }
}

/// True when the active mouse cursor is the system text-selection I-beam (`IDC_IBEAM`).
pub fn cursor_is_ibeam() -> bool {
    // SAFETY: reads global cursor handle and system I-beam handle without modifying memory.
    unsafe {
        let Ok(ibeam) = LoadCursorW(None, IDC_IBEAM) else {
            return false;
        };
        let mut info = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        GetCursorInfo(&mut info).is_ok()
            && (info.flags.0 & CURSOR_SHOWING.0) != 0
            && info.hCursor == ibeam
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_spec_is_not_held() {
        assert!(!held(&[]));
    }

    #[test]
    fn an_unused_virtual_key_is_up() {
        assert!(!held(&[&[0xFE]]));
    }
}
