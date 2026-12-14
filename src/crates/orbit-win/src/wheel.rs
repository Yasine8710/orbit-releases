//! Mouse wheel (and, once armed, left click) for the ring while it is open.
//! The ring window is click-through, so it never sees the mouse; a low-level mouse hook does.
//! Install it only while the ring is open: it swallows vertical wheel events then, and nothing after.
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK, MSLLHOOKSTRUCT,
    WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL,
};

pub enum MouseEv {
    /// Wheel delta: positive is away from the user (up), 120 per notch.
    Wheel(i32),
    /// Left button released while clicks are captured.
    Click,
}

type Sink = Box<dyn Fn(MouseEv)>;

thread_local! {
    static HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
    static CLICKS: Cell<bool> = const { Cell::new(false) };
    static DOWN: Cell<bool> = const { Cell::new(false) };
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

/// Starts sending wheel events to `sink`. Call on the thread that runs the message loop.
/// The sink must return fast (post an event, nothing more): Windows drops slow hooks.
pub fn start(sink: impl Fn(MouseEv) + 'static) {
    stop();
    SINK.with(|s| *s.borrow_mut() = Some(Box::new(sink)));
    CLICKS.with(|c| c.set(false));
    // SAFETY: the hook procedure is a plain function in this module; the handle is kept and removed in `stop`.
    let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(proc), None, 0) };
    match hook {
        Ok(h) => HOOK.with(|c| c.set(Some(h))),
        Err(_) => SINK.with(|s| *s.borrow_mut() = None), // no wheel then; the keys still work
    }
}

/// From now on left clicks are swallowed too and reported as `MouseEv::Click`.
pub fn capture_clicks() {
    CLICKS.with(|c| c.set(HOOK.with(|h| h.get().is_some())));
}

pub fn stop() {
    if let Some(h) = HOOK.with(|c| c.take()) {
        // SAFETY: `h` came from SetWindowsHookExW in `start` and is removed once.
        let _ = unsafe { UnhookWindowsHookEx(h) };
    }
    CLICKS.with(|c| c.set(false));
    DOWN.with(|c| c.set(false));
    SINK.with(|s| *s.borrow_mut() = None);
}

fn send(ev: MouseEv) {
    SINK.with(|s| {
        if let Some(f) = s.borrow().as_ref() {
            f(ev);
        }
    });
}

unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let msg = wparam.0 as u32;
        if msg == WM_MOUSEWHEEL {
            // SAFETY: for WH_MOUSE_LL with HC_ACTION, lparam points to an MSLLHOOKSTRUCT.
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            send(MouseEv::Wheel((info.mouseData >> 16) as u16 as i16 as i32));
            return LRESULT(1);
        }
        if msg == WM_LBUTTONDOWN && CLICKS.with(|c| c.get()) {
            DOWN.with(|c| c.set(true));
            return LRESULT(1);
        }
        // Only a release whose press was swallowed: a press the app already saw keeps its release.
        if msg == WM_LBUTTONUP && DOWN.with(|c| c.replace(false)) {
            send(MouseEv::Click);
            return LRESULT(1);
        }
    }
    // SAFETY: passes the event on unchanged, as the hook contract requires.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
