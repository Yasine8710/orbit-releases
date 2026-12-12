//! The Orbit Bar's window helpers: placing it at the screen edge without focus, the full screen check and the mouse button check.
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, SHQueryUserNotificationState, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE,
    ABM_SETPOS, APPBARDATA, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
    SetWindowPos, GWL_STYLE, HWND_TOPMOST, SWP_NOACTIVATE, WM_APP,
};

/// A rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Puts the window at `r`, above other windows, without taking focus.
pub fn place(hwnd: isize, r: Rect) {
    // SAFETY: Win32 call on this process's own window.
    unsafe {
        let _ = SetWindowPos(
            HWND(hwnd as _),
            Some(HWND_TOPMOST),
            r.x,
            r.y,
            r.w,
            r.h,
            SWP_NOACTIVATE,
        );
    }
}

fn appbar_data(hwnd: isize) -> APPBARDATA {
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: HWND(hwnd as _),
        uCallbackMessage: WM_APP + 1,
        ..Default::default()
    }
}

/// Tells the shell this window is a bar along a screen edge, so windows keep out of its strip. Call once; `appbar_remove` gives the
/// strip back.
pub fn appbar_register(hwnd: isize) {
    let mut d = appbar_data(hwnd);
    // SAFETY: shell call on this process's own window with a correctly sized APPBARDATA.
    unsafe {
        SHAppBarMessage(ABM_NEW, &mut d);
    }
}

pub fn appbar_remove(hwnd: isize) {
    let mut d = appbar_data(hwnd);
    // SAFETY: as in `appbar_register`.
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut d);
    }
}

/// Reserves a strip of `height` pixels along the top of `monitor`. The window is not moved: the strip is only what the shell keeps
/// other windows out of, the bar inside it can be narrower.
pub fn appbar_reserve_top(hwnd: isize, monitor: Rect, height: i32) {
    let mut d = appbar_data(hwnd);
    d.uEdge = ABE_TOP;
    d.rc = RECT {
        left: monitor.x,
        top: monitor.y,
        right: monitor.x + monitor.w,
        bottom: monitor.y + height,
    };
    // SAFETY: shell calls on this process's own window; the shell may move the rectangle clear of other bars.
    unsafe {
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        d.rc.bottom = d.rc.top + height;
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
}

/// The monitor (full bounds) of the window that has the keyboard, or of the primary screen when none has it, and whether that window
/// is a full screen one (see `orbit_core::bar::covers_screen`): a game, a player, a browser in full screen. Orbit's own windows never
/// count as full screen.
fn foreground_fullscreen() -> (Rect, bool) {
    // SAFETY: plain queries on the foreground window and monitor handles the system just returned; the buffers are local.
    unsafe {
        let h = GetForegroundWindow();
        let mon = if h.0.is_null() {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
        } else {
            MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)
        };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return (Rect::default(), false);
        }
        let m = mi.rcMonitor;
        let rect = Rect {
            x: m.left,
            y: m.top,
            w: m.right - m.left,
            h: m.bottom - m.top,
        };
        if h.0.is_null() {
            return (rect, false);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let mut r = RECT::default();
        if pid == GetCurrentProcessId() || GetWindowRect(h, &mut r).is_err() {
            return (rect, false);
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(h, &mut class).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        let full = orbit_core::bar::covers_screen(
            (r.left, r.top, r.right, r.bottom),
            (m.left, m.top, m.right, m.bottom),
            style,
            &class,
        );
        (rect, full)
    }
}

/// The screen a full screen app, a game, a presentation or a full screen video owns, if any: the bar on that screen stays hidden.
/// Windows reports presentations and full screen games for the whole session, so those count for the screen of the window in front.
pub fn fullscreen_monitor() -> Option<Rect> {
    let (mon, full) = foreground_fullscreen();
    (full || notification_state_busy()).then_some(mon)
}

/// True while a full screen app, a game, a presentation or a full screen video owns a screen.
pub fn fullscreen_busy() -> bool {
    fullscreen_monitor().is_some()
}

fn notification_state_busy() -> bool {
    // SAFETY: plain shell query.
    match unsafe { SHQueryUserNotificationState() } {
        Ok(s) => s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE,
        Err(_) => false,
    }
}

/// True while the left or right mouse button is held (a drag toward the edge must not open the bar).
pub fn button_down() -> bool {
    // SAFETY: plain key state query; the high bit is set while the button is down.
    unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) | GetAsyncKeyState(VK_RBUTTON.0 as i32)) < 0 }
}
