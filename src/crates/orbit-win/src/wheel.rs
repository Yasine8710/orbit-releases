//! Mouse wheel, click-after-wheel arming, and outside-click dismissal for the Ring/Stack menu.
//! The low-level mouse hook is installed only while the menu is open, and removed as soon as it closes.
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK, MSLLHOOKSTRUCT,
    WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEWHEEL, WM_RBUTTONDOWN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl RectI {
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
}

pub enum MouseEv {
    /// Wheel delta: positive is away from the user (up), 120 per notch.
    Wheel(i32),
    /// Left button released while wheel-armed click capture is active.
    Click,
    /// Mouse button pressed outside the open menu bounds (when wheel click capture is not armed).
    Dismiss,
}

type Sink = Box<dyn Fn(MouseEv)>;

thread_local! {
    static HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
    static BOUNDS: Cell<Option<RectI>> = const { Cell::new(None) };
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static DOWN: Cell<bool> = const { Cell::new(false) };
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

/// Starts sending wheel, wheel-armed click, and outside-click events to `sink`.
/// Call on the thread that runs the message loop; the sink must return fast.
pub fn start(bounds: Option<RectI>, sink: impl Fn(MouseEv) + 'static) {
    stop();
    SINK.with(|s| *s.borrow_mut() = Some(Box::new(sink)));
    BOUNDS.with(|b| b.set(bounds));
    // SAFETY: the hook procedure is a plain function in this module; the handle is kept and removed in `stop`.
    let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(proc), None, 0) };
    match hook {
        Ok(h) => HOOK.with(|c| c.set(Some(h))),
        Err(_) => SINK.with(|s| *s.borrow_mut() = None), // no wheel/outside-click then; the keys still work
    }
}

/// Arms left-click capture after a wheel step so clicking anywhere runs the highlighted action.
pub fn arm_click() {
    ARMED.with(|c| c.set(HOOK.with(Cell::get).is_some()));
}

/// Disarms wheel-step click capture once the pointer moves onto another action.
pub fn disarm_click() {
    ARMED.with(|c| c.set(false));
    DOWN.with(|c| c.set(false));
}

pub fn stop() {
    if let Some(h) = HOOK.with(Cell::take) {
        // SAFETY: `h` came from SetWindowsHookExW in `start` and is removed once.
        let _ = unsafe { UnhookWindowsHookEx(h) };
    }
    BOUNDS.with(|b| b.set(None));
    ARMED.with(|c| c.set(false));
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

fn handle_button_down(msg: u32, pt_x: i32, pt_y: i32) -> bool {
    if msg == WM_LBUTTONDOWN && ARMED.with(Cell::get) {
        DOWN.with(|c| c.set(true));
        return true;
    }
    if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN)
        && BOUNDS
            .with(Cell::get)
            .is_some_and(|r| !r.contains(pt_x, pt_y))
    {
        send(MouseEv::Dismiss);
    }
    false
}

unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let msg = wparam.0 as u32;
        // SAFETY: for WH_MOUSE_LL with HC_ACTION, lparam points to an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if msg == WM_MOUSEWHEEL {
            send(MouseEv::Wheel((info.mouseData >> 16) as u16 as i16 as i32));
            return LRESULT(1);
        }
        // Only a release whose press was swallowed: a press the app already saw keeps its release.
        if msg == WM_LBUTTONUP && DOWN.with(|c| c.replace(false)) {
            send(MouseEv::Click);
            return LRESULT(1);
        }
        if handle_button_down(msg, info.pt.x, info.pt.y) {
            return LRESULT(1);
        }
    }
    // SAFETY: passes the event on unchanged, as the hook contract requires.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_half_open_bounds() {
        let r = RectI {
            x: 100,
            y: 200,
            w: 50,
            h: 40,
        };
        assert!(r.contains(100, 200));
        assert!(r.contains(149, 239));
        assert!(!r.contains(150, 200));
        assert!(!r.contains(100, 240));
        assert!(!r.contains(99, 210));
    }

    #[test]
    fn arm_and_disarm_click_resets_state() {
        stop();
        assert!(!ARMED.with(Cell::get));
        // Without an installed hook, arm_click remains false; simulate armed state directly to verify disarm/stop cleanup.
        ARMED.with(|c| c.set(true));
        DOWN.with(|c| c.set(true));
        disarm_click();
        assert!(!ARMED.with(Cell::get));
        assert!(!DOWN.with(Cell::get));
    }
}
