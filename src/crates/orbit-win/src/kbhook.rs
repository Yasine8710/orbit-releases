//! A low-level keyboard hook for Orbit Bar. While `set` turns them on: a lone tap on the Windows key opens Orbit's Start instead of
//! Windows' own (Windows key shortcuts such as Win+E still reach Windows), and the volume keys change the volume without Windows'
//! pop-up, so Orbit can show its own. Keys Orbit itself sends (injected) always pass untouched, so Orbit can still open Windows'
//! Start on purpose. The hook runs on its own thread with its own message loop and only reads a few atomics, so it never holds keys up.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_LWIN, VK_RWIN, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, SetWindowsHookExW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// What the hook saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// The Windows key was pressed and released alone.
    WinTap,
    /// A volume key: +1 up, -1 down, 0 mute.
    Volume(i32),
}

/// A key Windows assigns to nothing: pressed between the Windows key's press and release, it stops Start from opening.
const MASK: u16 = 0xE8;

static WIN: AtomicBool = AtomicBool::new(false);
static VOL: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static COMBO: AtomicBool = AtomicBool::new(false);
type Sink = Box<dyn Fn(Key) + Send + Sync>;
static SINK: OnceLock<Sink> = OnceLock::new();

/// Installs the hook once, on its own thread. `sink` gets what the hook saw; it must return at once (post an event, nothing more).
pub fn start(sink: impl Fn(Key) + Send + Sync + 'static) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = SINK.set(Box::new(sink));
    std::thread::spawn(|| {
        // SAFETY: the hook procedure is a plain function with the system's signature; the message loop keeps it running on this
        // thread for the life of the process.
        unsafe {
            if SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0).is_err() {
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        }
    });
}

/// What the hook takes over. Both off: every key passes as if the hook were not there.
pub fn set(win_key: bool, volume_keys: bool) {
    WIN.store(win_key, Ordering::SeqCst);
    VOL.store(volume_keys, Ordering::SeqCst);
}

fn emit(k: Key) {
    if let Some(s) = SINK.get() {
        s(k);
    }
}

fn key(vk: u16, up: bool) -> INPUT {
    let mut flags = if up {
        KEYEVENTF_KEYUP
    } else {
        Default::default()
    };
    if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION the system passes a valid KBDLLHOOKSTRUCT in lParam.
        let k = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let msg = wp.0 as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
        let vk = k.vkCode as u16;
        if !injected {
            if VOL.load(Ordering::SeqCst)
                && (vk == VK_VOLUME_UP.0 || vk == VK_VOLUME_DOWN.0 || vk == VK_VOLUME_MUTE.0)
            {
                if down {
                    emit(Key::Volume(if vk == VK_VOLUME_UP.0 {
                        1
                    } else if vk == VK_VOLUME_DOWN.0 {
                        -1
                    } else {
                        0
                    }));
                }
                return LRESULT(1); // Windows never sees it, so its pop-up does not show
            }
            if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
                if down {
                    if !WIN_DOWN.swap(true, Ordering::SeqCst) {
                        COMBO.store(false, Ordering::SeqCst);
                    }
                } else if up
                    && WIN_DOWN.swap(false, Ordering::SeqCst)
                    && WIN.load(Ordering::SeqCst)
                    && !COMBO.load(Ordering::SeqCst)
                {
                    // A tap alone: the mask key, then the release itself, so Windows sees Win, mask, Win up and opens nothing.
                    let inputs = [key(MASK, false), key(MASK, true), key(vk, true)];
                    // SAFETY: sends three well-formed keyboard inputs; they come back to this hook as injected and pass.
                    unsafe {
                        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
                    }
                    emit(Key::WinTap);
                    return LRESULT(1);
                }
            } else if down && WIN_DOWN.load(Ordering::SeqCst) {
                COMBO.store(true, Ordering::SeqCst); // Win + another key: a Windows shortcut, left alone
            }
        }
    }
    // SAFETY: hands the event on to the next hook, as every hook must.
    unsafe { CallNextHookEx(None, code, wp, lp) }
}
