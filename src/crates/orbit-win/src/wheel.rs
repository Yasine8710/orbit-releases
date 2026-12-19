//! Low-level mouse hook (`WH_MOUSE_LL`), installed only while needed:
//! 1. Wheel scrolling, click-after-wheel and outside-click dismissal while the Ring/Stack menu is open
//! 2. Opt-in quick mouse trigger (`Alt+Right`, `Ctrl+Right`, `Middle-click`, or holding the right button) to open the menu
//! 3. Opt-in drag / double-click selection detection for the floating selection badge
//! 4. Outside-click / wheel dismissal for the floating selection badge
//!
//! When both opt-in features are off and no overlay needs the hook, `WH_MOUSE_LL` is not installed.
use crate::keys;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, KillTimer, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK,
    LLMHF_INJECTED, MSLLHOOKSTRUCT, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerMode {
    Off,
    AltRight,
    CtrlRight,
    Middle,
    /// Hold the right button: a press shorter than `HOLD` is replayed as a normal right click.
    RightHold,
}

/// How far the held right button may move before it counts as a drag.
const HOLD_SLOP: i32 = 8;
/// Marks Orbit's own replayed right clicks (`dwExtraInfo`), so the hook lets them pass.
const REPLAY_TAG: usize = 0x4F52_4254;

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
    /// Left button released while ring clicks are captured (after a wheel step).
    Click,
    /// A button pressed outside the open Ring/Stack menu, while clicks are not captured. The click still reaches the app.
    Dismiss,
    /// Click or wheel outside the open floating badge.
    DismissBadge,
    /// Configured quick mouse trigger fired at physical `(x, y)`.
    QuickOpen(i32, i32),
    /// Drag or double-click ended at physical `(x, y)` with `is_text_cursor` indicating whether the I-beam cursor was active.
    SelectionCandidate(i32, i32, bool),
    /// The right button held for `RightHold` was let go after the menu opened.
    HoldRelease,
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
    static RING_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static RING_BOUNDS: Cell<Option<RectI>> = const { Cell::new(None) };
    static CLICKS: Cell<bool> = const { Cell::new(false) };
    static DOWN: Cell<bool> = const { Cell::new(false) };
    static BADGE_RECT: Cell<Option<RectI>> = const { Cell::new(None) };
    static SEL_BTN: Cell<bool> = const { Cell::new(false) };
    static TRIGGER: Cell<TriggerMode> = const { Cell::new(TriggerMode::Off) };
    /// How long a right press is held back before `RightHold` opens the menu.
    static HOLD_MS: Cell<u32> = const { Cell::new(350) };
    static SWALLOW_R: Cell<bool> = const { Cell::new(false) };
    static SWALLOW_M: Cell<bool> = const { Cell::new(false) };
    static DOWN_POS: Cell<Option<Press>> = const { Cell::new(None) };
    static LAST_UP: Cell<Option<Press>> = const { Cell::new(None) };
    /// A right press held back for `RightHold`: where it went down, and whether the menu already opened for it.
    static HOLD: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    static HOLD_FIRED: Cell<bool> = const { Cell::new(false) };
    static HOLD_TIMER: Cell<usize> = const { Cell::new(0) };
}

fn hold_cancel_timer() {
    let id = HOLD_TIMER.with(|c| c.replace(0));
    if id != 0 {
        // SAFETY: a thread timer this module set; killing it twice is harmless.
        let _ = unsafe { KillTimer(None, id) };
    }
}

/// The held press lasted the hold time: open the menu where it went down.
unsafe extern "system" fn hold_tick(_: windows::Win32::Foundation::HWND, _: u32, _: usize, _: u32) {
    hold_cancel_timer();
    if let Some((x, y)) = HOLD.with(Cell::get) {
        HOLD_FIRED.with(|c| c.set(true));
        send(MouseEv::QuickOpen(x, y));
    }
}

/// Sends the held-back right press (and its release) on to the app, as if Orbit had not been there.
fn replay_right(down: bool, up: bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEINPUT,
    };
    let ev = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                dwExtraInfo: REPLAY_TAG,
                ..Default::default()
            },
        },
    };
    let mut list = vec![];
    if down {
        list.push(ev(MOUSEEVENTF_RIGHTDOWN));
    }
    if up {
        list.push(ev(MOUSEEVENTF_RIGHTUP));
    }
    // SAFETY: a slice of fully initialised INPUT structs.
    unsafe { SendInput(&list, std::mem::size_of::<INPUT>() as i32) };
}

fn needs_hook() -> bool {
    RING_ACTIVE.with(Cell::get)
        || BADGE_RECT.with(Cell::get).is_some()
        || SEL_BTN.with(Cell::get)
        || TRIGGER.with(Cell::get) != TriggerMode::Off
}

fn sync_hook() {
    let want = needs_hook() && SINK.with(|s| s.borrow().is_some());
    let has = HOOK.with(Cell::get).is_some();
    if want && !has {
        // SAFETY: `proc` is a plain extern "system" function in this module; the handle is kept in HOOK and removed in sync_hook/stop.
        if let Ok(h) = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(proc), None, 0) } {
            HOOK.with(|c| c.set(Some(h)));
        }
    } else if !want && has {
        if let Some(h) = HOOK.with(Cell::take) {
            // SAFETY: `h` came from SetWindowsHookExW above and is removed once.
            let _ = unsafe { UnhookWindowsHookEx(h) };
        }
        SWALLOW_R.with(|c| c.set(false));
        SWALLOW_M.with(|c| c.set(false));
        hold_cancel_timer();
        HOLD.with(|c| c.set(None));
        HOLD_FIRED.with(|c| c.set(false));
        DOWN_POS.with(|c| c.set(None));
        CLICKS.with(|c| c.set(false));
        DOWN.with(|c| c.set(false));
    }
}

/// Configures the opt-in mouse listeners and installs/uninstalls `WH_MOUSE_LL` as needed.
pub fn configure(
    selection_button: bool,
    trigger: TriggerMode,
    hold_ms: u32,
    sink: impl Fn(MouseEv) + 'static,
) {
    SINK.with(|s| *s.borrow_mut() = Some(Box::new(sink)));
    SEL_BTN.with(|c| c.set(selection_button));
    TRIGGER.with(|c| c.set(trigger));
    HOLD_MS.with(|c| c.set(hold_ms));
    sync_hook();
}

/// Marks the Ring/Stack menu as open (with its window rectangle) or closed, and updates hook installation.
pub fn set_ring_active(active: bool, bounds: Option<RectI>) {
    RING_ACTIVE.with(|c| c.set(active));
    RING_BOUNDS.with(|c| c.set(bounds.filter(|_| active)));
    CLICKS.with(|c| c.set(false));
    DOWN.with(|c| c.set(false));
    if active {
        DOWN_POS.with(|c| c.set(None));
    }
    sync_hook();
}

/// After a wheel step: the next left click anywhere is swallowed and reported as `MouseEv::Click`.
pub fn arm_click() {
    CLICKS.with(|c| c.set(RING_ACTIVE.with(Cell::get) && HOOK.with(Cell::get).is_some()));
}

/// The pointer moved onto another action: clicks reach the menu (and the apps) again.
pub fn disarm_click() {
    CLICKS.with(|c| c.set(false));
    DOWN.with(|c| c.set(false));
}

/// A press outside the open menu closes it, unless clicks are captured.
fn ring_outside(x: i32, y: i32) {
    if RING_ACTIVE.with(Cell::get)
        && !CLICKS.with(Cell::get)
        && RING_BOUNDS
            .with(Cell::get)
            .is_some_and(|r| !r.contains(x, y))
    {
        send(MouseEv::Dismiss);
    }
}

/// Sets or clears the open floating badge bounds (in physical pixels).
pub fn set_badge_rect(rect: Option<RectI>) {
    BADGE_RECT.with(|c| c.set(rect));
    sync_hook();
}

pub fn stop() {
    RING_ACTIVE.with(|c| c.set(false));
    RING_BOUNDS.with(|c| c.set(None));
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
        TriggerMode::Off | TriggerMode::Middle | TriggerMode::RightHold => false,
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

fn handle_wheel(mouse_data: u32, ring_active: bool, badge: Option<RectI>) -> bool {
    if ring_active {
        send(MouseEv::Wheel((mouse_data >> 16) as u16 as i16 as i32));
        return true;
    }
    if badge.is_some() {
        send(MouseEv::DismissBadge);
    }
    false
}

fn handle_rbutton_down(x: i32, y: i32, badge: Option<RectI>) -> bool {
    ring_outside(x, y);
    if badge.is_some_and(|b| b.contains(x, y)) {
        return false;
    }
    if trigger_pressed(TRIGGER.with(Cell::get)) {
        SWALLOW_R.with(|c| c.set(true));
        return true;
    }
    if badge.is_some() {
        send(MouseEv::DismissBadge);
    }
    if TRIGGER.with(Cell::get) == TriggerMode::RightHold
        && !keys::is_down(VK_CTRL)
        && !keys::is_down(VK_ALT)
        && !keys::is_down(VK_SHIFT)
    {
        hold_cancel_timer();
        HOLD.with(|c| c.set(Some((x, y))));
        HOLD_FIRED.with(|c| c.set(false));
        // SAFETY: a thread timer; `hold_tick` runs from this thread's message loop.
        let id = unsafe { SetTimer(None, 0, HOLD_MS.with(Cell::get), Some(hold_tick)) };
        HOLD_TIMER.with(|c| c.set(id));
        return true;
    }
    false
}

/// The held right button let go: swallow it if the menu opened, otherwise hand the whole click to the app.
fn handle_rbutton_up() -> bool {
    if HOLD.with(Cell::take).is_none() {
        return false;
    }
    hold_cancel_timer();
    if HOLD_FIRED.with(|c| c.replace(false)) {
        send(MouseEv::HoldRelease);
    } else {
        replay_right(true, true);
    }
    true
}

/// Moving while the right button is held back means a drag: give the press to the app now and stop waiting.
fn handle_move(x: i32, y: i32) {
    let Some((hx, hy)) = HOLD.with(Cell::get) else {
        return;
    };
    if HOLD_FIRED.with(Cell::get) || ((x - hx).abs() < HOLD_SLOP && (y - hy).abs() < HOLD_SLOP) {
        return;
    }
    hold_cancel_timer();
    HOLD.with(|c| c.set(None));
    replay_right(true, false); // its real release then reaches the app on its own
}

fn handle_mbutton_down(x: i32, y: i32, badge: Option<RectI>) -> bool {
    ring_outside(x, y);
    if TRIGGER.with(Cell::get) == TriggerMode::Middle {
        SWALLOW_M.with(|c| c.set(true));
        return true;
    }
    if badge.is_some_and(|b| !b.contains(x, y)) {
        send(MouseEv::DismissBadge);
    }
    false
}

fn handle_lbutton_down(x: i32, y: i32, time: u32, ring_active: bool, badge: Option<RectI>) -> bool {
    if ring_active && CLICKS.with(Cell::get) {
        DOWN.with(|c| c.set(true));
        return true;
    }
    ring_outside(x, y);
    let in_badge = badge.is_some_and(|b| b.contains(x, y));
    if badge.is_some() && !in_badge {
        send(MouseEv::DismissBadge);
    }
    if ring_active || in_badge {
        DOWN_POS.with(|c| c.set(None));
    } else if SEL_BTN.with(Cell::get) {
        let ibeam = keys::cursor_is_ibeam();
        DOWN_POS.with(|c| c.set(Some(Press { x, y, time, ibeam })));
    }
    false
}

fn handle_lbutton_up(x: i32, y: i32, time: u32, ring_active: bool, badge: Option<RectI>) -> bool {
    if ring_active && DOWN.with(|c| c.replace(false)) {
        send(MouseEv::Click);
        return true;
    }
    if !SEL_BTN.with(Cell::get) {
        return false;
    }
    let Some(down) = DOWN_POS.with(Cell::take) else {
        return false;
    };
    let up = Press {
        x,
        y,
        time,
        ibeam: keys::cursor_is_ibeam(),
    };
    let prev = LAST_UP.with(|c| c.replace(Some(up)));
    let in_badge = badge.is_some_and(|b| b.contains(x, y));
    if !ring_active && !in_badge && is_selection_gesture(down, up, prev) {
        send(MouseEv::SelectionCandidate(x, y, down.ibeam || up.ibeam));
    }
    false
}

fn dispatch_mouse(msg: u32, info: &MSLLHOOKSTRUCT) -> bool {
    let (x, y, time) = (info.pt.x, info.pt.y, info.time);
    let right = matches!(msg, WM_RBUTTONDOWN | WM_RBUTTONUP);
    // Orbit's own replay of a short right click. A tag, not a count: Windows can hand a replayed press
    // straight to the app without this hook seeing it, and a count then let the next held press through.
    if right && info.flags & LLMHF_INJECTED != 0 && info.dwExtraInfo == REPLAY_TAG {
        return false;
    }
    let ring_active = RING_ACTIVE.with(Cell::get);
    let badge = BADGE_RECT.with(Cell::get);
    match msg {
        WM_MOUSEWHEEL => handle_wheel(info.mouseData, ring_active, badge),
        WM_RBUTTONDOWN => handle_rbutton_down(x, y, badge),
        WM_RBUTTONUP if SWALLOW_R.with(|c| c.replace(false)) => {
            send(MouseEv::QuickOpen(x, y));
            true
        }
        WM_RBUTTONUP => handle_rbutton_up(),
        WM_MOUSEMOVE => {
            handle_move(x, y);
            false
        }
        WM_MBUTTONDOWN => handle_mbutton_down(x, y, badge),
        WM_MBUTTONUP if SWALLOW_M.with(|c| c.replace(false)) => {
            send(MouseEv::QuickOpen(x, y));
            true
        }
        WM_LBUTTONDOWN => handle_lbutton_down(x, y, time, ring_active, badge),
        WM_LBUTTONUP => handle_lbutton_up(x, y, time, ring_active, badge),
        _ => false,
    }
}

unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for WH_MOUSE_LL with HC_ACTION, lparam points to an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if dispatch_mouse(wparam.0 as u32, info) {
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
        assert!(!r.contains(99, 200));
    }

    #[test]
    fn hook_not_needed_when_defaults_off() {
        stop();
        assert!(!needs_hook());
        set_ring_active(true, None);
        assert!(needs_hook());
        set_ring_active(false, None);
        assert!(!needs_hook());
    }

    #[test]
    fn disarm_releases_captured_clicks() {
        stop();
        CLICKS.with(|c| c.set(true));
        DOWN.with(|c| c.set(true));
        disarm_click();
        assert!(!CLICKS.with(Cell::get) && !DOWN.with(Cell::get));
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
