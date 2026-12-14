//! Phase 0 spike for ADR-005: RegisterHotKey latency and hold/release detection by polling.
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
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

fn send(v: &[INPUT]) {
    // SAFETY: slice of fully initialised INPUT structs.
    unsafe { SendInput(v, std::mem::size_of::<INPUT>() as i32) };
}

fn main() {
    // SAFETY: Win32 calls on this thread's own message queue; SendInput targets only the keys we register.
    unsafe {
        RegisterHotKey(
            None,
            1,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_F11.0 as u32,
        )
        .expect("register");
        let t0 = Instant::now();
        let chord = [
            key(VK_CONTROL, false),
            key(VK_MENU, false),
            key(VK_F11, false),
        ];
        send(&chord);
        let mut msg = MSG::default();
        let mut got = None;
        while t0.elapsed() < Duration::from_secs(2) {
            if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_HOTKEY {
                    got = Some(t0.elapsed());
                    break;
                }
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        println!("WM_HOTKEY latency: {:?}", got);
        // Hold detection: chord stays down 400 ms, then release; poll like Orbit's key helper.
        std::thread::sleep(Duration::from_millis(400));
        let down = |vk: VIRTUAL_KEY| GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0;
        let held = down(VK_F11) && down(VK_CONTROL) && down(VK_MENU);
        let r0 = Instant::now();
        send(&[key(VK_F11, true), key(VK_MENU, true), key(VK_CONTROL, true)]);
        while down(VK_F11) || down(VK_CONTROL) || down(VK_MENU) {
            std::thread::sleep(Duration::from_millis(1));
            if r0.elapsed() > Duration::from_secs(1) {
                break;
            }
        }
        println!(
            "held seen: {held}; release detected after {:?}",
            r0.elapsed()
        );
        let _ = UnregisterHotKey(None, 1);
    }
}
