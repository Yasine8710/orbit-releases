//! The windows a taskbar lists, and what a click on one does: switch to it, minimize it, close it.
use std::ffi::c_void;
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, SetFocus, KEYEVENTF_KEYUP, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GW_OWNER,
    SW_MINIMIZE, SW_RESTORE, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

/// One window the taskbar would show.
#[derive(Debug, Clone, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// Full path of the owning program; empty for Windows Store apps, which all share one host program and so cannot be told apart.
    pub exe: String,
}

fn h(hwnd: isize) -> HWND {
    HWND(hwnd as *mut c_void)
}

fn title_of(hwnd: HWND) -> String {
    // SAFETY: reads the title of a window handle into a local buffer sized from the reported length.
    unsafe {
        let n = GetWindowTextLengthW(hwnd);
        if n <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; n as usize + 1];
        let got = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

fn exe_of(pid: u32) -> String {
    // SAFETY: opens a query-only handle, reads the image name into a local buffer, closes the handle.
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(p);
        if ok.is_ok() {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }
}

struct Collect {
    out: Vec<Win>,
    own_pid: u32,
}

unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the address of the `Collect` that `list` keeps alive for the whole enumeration.
    let c = &mut *(lparam.0 as *mut Collect);
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    // Owned windows (dialogs) belong to their owner's icon.
    if GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.0.is_null()) {
        return BOOL(1);
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 {
        return BOOL(1);
    }
    // Windows on another virtual desktop and suspended Store apps are "cloaked".
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    );
    if cloaked != 0 {
        return BOOL(1);
    }
    let title = title_of(hwnd);
    if title.is_empty() {
        return BOOL(1);
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == c.own_pid {
        return BOOL(1);
    }
    let mut exe = exe_of(pid);
    let lower = exe.to_lowercase();
    if lower.ends_with("\\applicationframehost.exe") {
        exe.clear();
    }
    // The desktop and the taskbar itself.
    if title == "Program Manager"
        || lower.ends_with("\\explorer.exe") && title == "Windows Shell Experience Host"
    {
        return BOOL(1);
    }
    c.out.push(Win {
        hwnd: hwnd.0 as isize,
        title,
        exe,
    });
    BOOL(1)
}

/// The windows to list, top of the stacking order first. Orbit's own windows are left out.
pub fn list() -> Vec<Win> {
    let mut c = Collect {
        out: Vec::new(),
        // SAFETY: plain query.
        own_pid: unsafe { GetCurrentProcessId() },
    };
    // SAFETY: the callback only runs during this call and `c` outlives it.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut c as *mut Collect as isize));
    }
    c.out
}

/// The window that has the keyboard, or 0.
pub fn foreground() -> isize {
    // SAFETY: plain query.
    unsafe { GetForegroundWindow().0 as isize }
}

/// Brings a window to the front, restoring it first if it is minimized. Windows only lets the process that last had input take
/// the foreground, so a tap on Alt (the usual way to be allowed) comes first.
pub fn activate(hwnd: isize) -> bool {
    let w = h(hwnd);
    // SAFETY: Win32 calls on a window handle; a handle that no longer exists makes them fail, which is checked.
    unsafe {
        if !IsWindow(Some(w)).as_bool() {
            return false;
        }
        if IsIconic(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
        keybd_event(VK_MENU.0 as u8, 0, Default::default(), 0);
        keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        let _ = BringWindowToTop(w);
        let ok = SetForegroundWindow(w).as_bool();
        let _ = SetFocus(Some(w));
        ok
    }
}

pub fn minimize(hwnd: isize) {
    // SAFETY: Win32 call on a window handle; a stale handle is ignored by the system.
    unsafe {
        let _ = ShowWindow(h(hwnd), SW_MINIMIZE);
    }
}

/// Asks a window to close, the way its close button does (it may ask to save first).
pub fn close(hwnd: isize) {
    // SAFETY: posts a message to a window handle; a stale handle makes the call fail harmlessly.
    unsafe {
        let _ = PostMessageW(Some(h(hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}
