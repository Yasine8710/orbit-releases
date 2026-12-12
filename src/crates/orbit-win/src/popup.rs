//! A plain popup window for the Orbit Bar, created here instead of by the window library.
//!
//! The bar must be see-through with clicks passing to the apps underneath. The window library does that with a layered window, and a
//! layered window hosting a web page is composited without alpha: the empty part of the bar showed up as an opaque band (a stale
//! title bar and black). So this window is never layered. It is a normal popup made see-through the way the window library does it
//! for its own transparent windows (blur behind with an empty region), and what is visible and clickable is set with a window
//! region (`set_region`): everything outside the region is invisible and lets clicks through.
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::num::NonZeroIsize;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmEnableBlurBehindWindow, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, RGN_OR,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassExW, ShowWindow,
    IDC_ARROW, SW_HIDE, SW_SHOWNOACTIVATE, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

/// The window handle in the form the web view builder wants.
pub struct Handle(pub isize);

impl HasWindowHandle for Handle {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let h = NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(h));
        // SAFETY: the handle is a live window of this process for as long as the owner keeps it, and the borrow is only used while
        // the web view is being built on the same thread.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the default handling for every message; this window needs nothing of its own.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Creates the window, hidden, never taking the keyboard, above other windows, and see-through. Sizes are physical pixels.
pub fn create(x: i32, y: i32, width: i32, height: i32) -> Option<isize> {
    // SAFETY: registers a window class and creates a window with valid arguments; a class that is already registered makes the
    // second registration fail harmlessly.
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class = w!("OrbitBarWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class,
            w!("Orbit Bar"),
            WS_POPUP,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .ok()?;
        // An empty blur region makes the window fully transparent where the page is.
        let region = CreateRectRgn(0, 0, -1, -1);
        let bb = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: true.into(),
            hRgnBlur: region,
            fTransitionOnMaximized: false.into(),
        };
        let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
        let _ = DeleteObject(region.into());
        Some(hwnd.0 as isize)
    }
}

pub fn show(hwnd: isize) {
    // SAFETY: Win32 call on this process's own window.
    unsafe {
        let _ = ShowWindow(HWND(hwnd as _), SW_SHOWNOACTIVATE);
    }
}

pub fn hide(hwnd: isize) {
    // SAFETY: Win32 call on this process's own window.
    unsafe {
        let _ = ShowWindow(HWND(hwnd as _), SW_HIDE);
    }
}

pub fn destroy(hwnd: isize) {
    // SAFETY: destroys this process's own window.
    unsafe {
        let _ = DestroyWindow(HWND(hwnd as _));
    }
}

/// Limits what is visible and clickable to the union of `rects` (left, top, right, bottom in physical pixels from the window's
/// top left). Everything else is invisible and clicks go through to the apps underneath.
pub fn set_region(hwnd: isize, rects: &[(i32, i32, i32, i32)]) {
    // SAFETY: builds a region from rectangles, hands it to the window (which then owns it), and frees the temporary parts.
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        for &(l, t, r, b) in rects {
            let part = CreateRectRgn(l, t, r.max(l), b.max(t));
            CombineRgn(Some(all), Some(all), Some(part), RGN_OR);
            let _ = DeleteObject(part.into());
        }
        SetWindowRgn(HWND(hwnd as _), Some(all), true);
    }
}
