//! Pointer and monitor geometry in physical pixels.
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The monitor under a point: its work area (without the taskbar) and its scale factor (1.0 at 96 dpi).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub work: Area,
    pub scale: f64,
}

pub fn cursor() -> (f64, f64) {
    let mut p = POINT::default();
    // SAFETY: writes into a local POINT.
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x as f64, p.y as f64)
}

pub fn monitor_at(x: f64, y: f64) -> Monitor {
    // SAFETY: plain queries on a monitor handle the OS just returned.
    unsafe {
        let hm = MonitorFromPoint(
            POINT {
                x: x as i32,
                y: y as i32,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(hm, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            }
        };
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        Monitor {
            work: Area {
                x: work.left as f64,
                y: work.top as f64,
                w: (work.right - work.left) as f64,
                h: (work.bottom - work.top) as f64,
            },
            scale: dx as f64 / 96.0,
        }
    }
}

/// Every monitor's full bounds (taskbar included), scale factor and whether it is the primary one. Never empty: if Windows lists
/// none, the primary monitor as `primary` reports it.
pub fn monitors() -> Vec<orbit_core::screens::Mon> {
    let mut list: Vec<_> = crate::shots::monitors()
        .into_iter()
        .map(|m| orbit_core::screens::Mon {
            x: m.rect.left,
            y: m.rect.top,
            w: m.rect.right - m.rect.left,
            h: m.rect.bottom - m.rect.top,
            scale: m.scale,
            primary: m.primary,
        })
        .collect();
    if list.is_empty() {
        let (a, scale) = primary();
        list.push(orbit_core::screens::Mon {
            x: a.x as i32,
            y: a.y as i32,
            w: a.w as i32,
            h: a.h as i32,
            scale,
            primary: true,
        });
    }
    list
}

/// The primary monitor's full bounds (taskbar included) and scale factor.
pub fn primary() -> (Area, f64) {
    // SAFETY: plain queries on a monitor handle the OS just returned.
    unsafe {
        let hm = MonitorFromPoint(
            POINT { x: 0, y: 0 },
            windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY,
        );
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let r = if GetMonitorInfoW(hm, &mut mi).as_bool() {
            mi.rcMonitor
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            }
        };
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (
            Area {
                x: r.left as f64,
                y: r.top as f64,
                w: (r.right - r.left) as f64,
                h: (r.bottom - r.top) as f64,
            },
            dx as f64 / 96.0,
        )
    }
}
