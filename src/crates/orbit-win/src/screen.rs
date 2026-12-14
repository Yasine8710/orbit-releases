//! Pointer and monitor geometry in physical pixels.
use windows::core::w;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The monitor under a point: its work area (without the taskbar) and the scale for sizing WebView windows on it.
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
            scale: dx as f64 / 96.0 * text_scale(),
        }
    }
}

/// Windows "Text size" (Settings > Accessibility), 1.0 to 2.25. WebView2, like Edge, makes every CSS pixel
/// that much bigger, so windows sized in CSS pixels must grow by it too or their page gets cut off.
pub fn text_scale() -> f64 {
    let mut data: u32 = 100;
    let mut len = std::mem::size_of::<u32>() as u32;
    // SAFETY: reads one DWORD into a local of the declared size.
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Accessibility"),
            w!("TextScaleFactor"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut _),
            Some(&mut len),
        )
    };
    text_factor(ok.is_ok().then_some(data))
}

/// The registry value is a percentage; missing or out of range means no change.
fn text_factor(percent: Option<u32>) -> f64 {
    match percent {
        Some(p @ 100..=225) => p as f64 / 100.0,
        _ => 1.0,
    }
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

#[cfg(test)]
mod tests {
    use super::text_factor;

    #[test]
    fn text_size_percent_to_factor() {
        assert_eq!(text_factor(None), 1.0);
        assert_eq!(text_factor(Some(100)), 1.0);
        assert_eq!(text_factor(Some(150)), 1.5);
        assert_eq!(text_factor(Some(225)), 2.25);
        assert_eq!(text_factor(Some(0)), 1.0);
        assert_eq!(text_factor(Some(400)), 1.0);
    }
}
