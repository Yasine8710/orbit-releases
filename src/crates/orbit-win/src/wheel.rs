//! Low-level mouse hook (`WH_MOUSE_LL`) for:
//! 1. Wheel scrolling & outside-click dismissal while the Ring/Stack menu is open
//! 2. Quick mouse trigger (`Alt+Right`, `Ctrl+Right`, or `Middle-click`) to open the menu
//! 3. Drag / double-click selection detection for the floating selection badge
//! 4. Outside-click / wheel dismissal for the floating selection badge
use crate::keys;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK, MSLLHOOKSTRUCT,
    WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN, WM_RBUTTONUP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerMode {
    Off,
    AltRight,
    CtrlRight,
    Middle,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEv {
    /// Wheel delta: positive is away from the user (up), 120 per notch.
    Wheel(i32),
    /// Click outside the open Ring/Stack menu.
    DismissRing,
    /// Click or wheel outside the open floating badge.
    DismissBadge,
    /// Configured quick mouse trigger fired at physical `(x, y)`.
    QuickOpen(i32, i32),
    /// Drag or double-click ended at physical `(x, y)` with `is_text_cursor` indicating whether the I-beam cursor was active.
    SelectionCandidate(i32, i32, bool),
}

type Sink = Box<dyn Fn(MouseEv)>;

#[derive(Clone, Copy)]
struct Press {
    x: i32,
    y: i32,
    time: u32,
    ibeam: bool,
}

const VK_CTRL: u16 = 0x11;
const VK_ALT: u16 = 0x12;
const VK_SHIFT: u16 = 0x10;

thread_local! {
    static HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
    static RING_RECT: Cell<Option<RectI>> = const { Cell::new(None) };
    static BADGE_RECT: Cell<Option<RectI>> = const { Cell::new(None) };
    static SEL_BTN: Cell<bool> = const { Cell::new(false) };
    static TRIGGER: Cell<TriggerMode> = const { Cell::new(TriggerMode::Off) };
    static SWALLOW_R: Cell<bool> = const { Cell::new(false) };
    static SWALLOW_M: Cell<bool> = const { Cell::new(false) };
    static DOWN_POS: Cell<Option<Press>> = const { Cell::new(None) };
    static LAST_UP: Cell<Option<Press>> = const { Cell::new(None) };
}

fn needs_hook() -> bool {
    SEL_BTN.with(|c| c.get())
        || TRIGGER.with(|c| c.get() != TriggerMode::Off)
        || RING_RECT.with(|c| c.get().is_some())
        || BADGE_RECT.with(|c| c.get().is_some())
}

fn sync_hook() {
    let want = needs_hook() && SINK.with(|s| s.borrow().is_some());
    let has = HOOK.with(|h| h.get().is_some());
    if want && !has {
        // SAFETY: `proc` is a plain extern "system" function in this module; the handle is kept in HOOK and removed in sync_hook/stop.
        if let Ok(h) = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(proc), None, 0) } {
            HOOK.with(|c| c.set(Some(h)));
        }
    } else if !want && has {
        if let Some(h) = HOOK.with(|c| c.take()) {
            // SAFETY: `h` came from SetWindowsHookExW above and is removed once.
            let _ = unsafe { UnhookWindowsHookEx(h) };
        }
        SWALLOW_R.with(|c| c.set(false));
        SWALLOW_M.with(|c| c.set(false));
        DOWN_POS.with(|c| c.set(None));
    }
}

/// Configures the global mouse listeners and installs/uninstalls the hook as needed.
pub fn configure(selection_button: bool, trigger: TriggerMode, sink: impl Fn(MouseEv) + 'static) {
    SINK.with(|s| *s.borrow_mut() = Some(Box::new(sink)));
    SEL_BTN.with(|c| c.set(selection_button));
    TRIGGER.with(|c| c.set(trigger));
    sync_hook();
}

/// Sets or clears the open Ring/Stack menu bounds (in physical pixels).
pub fn set_ring_rect(rect: Option<RectI>) {
    RING_RECT.with(|c| c.set(rect));
    if rect.is_some() {
        DOWN_POS.with(|c| c.set(None));
    }
    sync_hook();
}

/// Sets or clears the open floating badge bounds (in physical pixels).
pub fn set_badge_rect(rect: Option<RectI>) {
    BADGE_RECT.with(|c| c.set(rect));
    sync_hook();
}

pub fn stop() {
    RING_RECT.with(|c| c.set(None));
    BADGE_RECT.with(|c| c.set(None));
    SEL_BTN.with(|c| c.set(false));
    TRIGGER.with(|c| c.set(TriggerMode::Off));
    LAST_UP.with(|c| c.set(None));
    SINK.with(|s| *s.borrow_mut() = None);
    sync_hook();
}

fn send(ev: MouseEv) {
    SINK.with(|s| {
        if let Some(f) = s.borrow().as_ref() {
            f(ev);
        }
    });
}

fn trigger_pressed(mode: TriggerMode) -> bool {
    match mode {
        TriggerMode::AltRight => {
            keys::is_down(VK_ALT) && !keys::is_down(VK_CTRL) && !keys::is_down(VK_SHIFT)
        }
        TriggerMode::CtrlRight => {
            keys::is_down(VK_CTRL) && !keys::is_down(VK_ALT) && !keys::is_down(VK_SHIFT)
        }
        TriggerMode::Off | TriggerMode::Middle => false,
    }
}

fn is_selection_gesture(down: Press, up: Press, prev_up: Option<Press>) -> bool {
    let dx = (up.x - down.x) as i64;
    let dy = (up.y - down.y) as i64;
    let dist_sq = dx * dx + dy * dy;
    let elapsed = up.time.wrapping_sub(down.time);
    let is_drag = dist_sq >= 100 && elapsed < 10_000;
    let is_dbl = dist_sq < 64
        && prev_up.is_some_and(|p| {
            let pdx = (up.x - p.x) as i64;
            let pdy = (up.y - p.y) as i64;
            up.time.wrapping_sub(p.time) <= 500 && (pdx * pdx + pdy * pdy) < 100
        });
    is_drag || is_dbl
}

unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for WH_MOUSE_LL with HC_ACTION, lparam points to an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let (x, y, time) = (info.pt.x, info.pt.y, info.time);
        let ring = RING_RECT.with(|c| c.get());
        let badge = BADGE_RECT.with(|c| c.get());
        let msg = wparam.0 as u32;

        match msg {
            WM_MOUSEWHEEL => {
                if ring.is_some() {
                    send(MouseEv::Wheel((info.mouseData >> 16) as u16 as i16 as i32));
                    return LRESULT(1);
                }
                if badge.is_some() {
                    send(MouseEv::DismissBadge);
                }
            }
            WM_RBUTTONDOWN => {
                if badge.is_some_and(|b| b.contains(x, y)) {
                    // Let badge.html handle right-click (instant 1-click translate).
                } else if trigger_pressed(TRIGGER.with(|c| c.get())) {
                    SWALLOW_R.with(|c| c.set(true));
                    return LRESULT(1);
                } else {
                    if ring.is_some_and(|r| !r.contains(x, y)) {
                        send(MouseEv::DismissRing);
                    }
                    if badge.is_some() {
                        send(MouseEv::DismissBadge);
                    }
                }
            }
            WM_RBUTTONUP => {
                if SWALLOW_R.with(|c| c.replace(false)) {
                    send(MouseEv::QuickOpen(x, y));
                    return LRESULT(1);
                }
            }
            WM_MBUTTONDOWN => {
                if TRIGGER.with(|c| c.get() == TriggerMode::Middle) {
                    SWALLOW_M.with(|c| c.set(true));
                    return LRESULT(1);
                }
                if ring.is_some_and(|r| !r.contains(x, y)) {
                    send(MouseEv::DismissRing);
                }
                if badge.is_some_and(|b| !b.contains(x, y)) {
                    send(MouseEv::DismissBadge);
                }
            }
            WM_MBUTTONUP => {
                if SWALLOW_M.with(|c| c.replace(false)) {
                    send(MouseEv::QuickOpen(x, y));
                    return LRESULT(1);
                }
            }
            WM_LBUTTONDOWN => {
                let in_ring = ring.is_some_and(|r| r.contains(x, y));
                let in_badge = badge.is_some_and(|b| b.contains(x, y));
                if ring.is_some() && !in_ring {
                    send(MouseEv::DismissRing);
                }
                if badge.is_some() && !in_badge {
                    send(MouseEv::DismissBadge);
                }
                if in_ring || in_badge {
                    DOWN_POS.with(|c| c.set(None));
                } else if SEL_BTN.with(|c| c.get()) {
                    let ibeam = keys::cursor_is_ibeam();
                    DOWN_POS.with(|c| c.set(Some(Press { x, y, time, ibeam })));
                }
            }
            WM_LBUTTONUP if SEL_BTN.with(|c| c.get()) => {
                if let Some(down) = DOWN_POS.with(|c| c.take()) {
                    let up = Press {
                        x,
                        y,
                        time,
                        ibeam: keys::cursor_is_ibeam(),
                    };
                    let prev = LAST_UP.with(|c| c.replace(Some(up)));
                    let in_ring = ring.is_some_and(|r| r.contains(x, y));
                    let in_badge = badge.is_some_and(|b| b.contains(x, y));
                    if !in_ring && !in_badge && is_selection_gesture(down, up, prev) {
                        send(MouseEv::SelectionCandidate(x, y, down.ibeam || up.ibeam));
                    }
                }
            }
            _ => {}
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
        assert!(!r.contains(99, 200));
    }

    #[test]
    fn detects_drag_and_double_click_only() {
        let down = Press {
            x: 100,
            y: 100,
            time: 1000,
            ibeam: true,
        };
        // Short click with no prior click is ignored.
        let short_up = Press {
            x: 102,
            y: 101,
            time: 1080,
            ibeam: true,
        };
        assert!(!is_selection_gesture(down, short_up, None));
        // Drag >= 10px fires.
        let drag_up = Press {
            x: 120,
            y: 100,
            time: 1300,
            ibeam: true,
        };
        assert!(is_selection_gesture(down, drag_up, None));
        // Second click within 500ms at same spot fires double-click.
        let dbl_down = Press {
            x: 103,
            y: 102,
            time: 1220,
            ibeam: true,
        };
        let dbl_up = Press {
            x: 103,
            y: 102,
            time: 1280,
            ibeam: true,
        };
        assert!(is_selection_gesture(dbl_down, dbl_up, Some(short_up)));
        // Too slow (> 500ms) is not a double-click.
        let slow_up = Press {
            x: 103,
            y: 102,
            time: 1700,
            ibeam: true,
        };
        assert!(!is_selection_gesture(dbl_down, slow_up, Some(short_up)));
    }
}
