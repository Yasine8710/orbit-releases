//! Windows theme queries.
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Controls::MARGINS;

/// True when the taskbar is dark (so the tray glyph must be white). Defaults to dark if the value is missing.
pub fn taskbar_is_dark() -> bool {
    let mut data: u32 = 1;
    let mut len = std::mem::size_of::<u32>() as u32;
    // SAFETY: reads one DWORD into a local of the declared size.
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut _),
            Some(&mut len),
        )
    };
    if ok.is_err() {
        return true;
    }
    data == 0
}

/// True when apps should draw dark (the Windows "app mode" setting).
pub fn apps_use_dark() -> bool {
    let mut data: u32 = 1;
    let mut len = std::mem::size_of::<u32>() as u32;
    // SAFETY: reads one DWORD into a local of the declared size.
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut _),
            Some(&mut len),
        )
    };
    ok.is_err() || data == 0
}

/// The Windows build number, or 0 if it cannot be read.
pub fn build_number() -> u32 {
    let mut buf = [0u16; 16];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: reads a registry string into a local buffer of the declared size.
    let ok = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        )
    };
    if ok.is_err() {
        return 0;
    }
    String::from_utf16_lossy(&buf)
        .trim_end_matches('\0')
        .parse()
        .unwrap_or(0)
}

/// Mica (system material behind the window) needs Windows 11 22H2 or later.
pub fn has_mica() -> bool {
    build_number() >= 22621
}

/// Dark or light title bar, and optionally the Mica backdrop. Returns false if Mica was asked for but is unavailable.
pub fn style_window(hwnd: isize, dark: bool, mica: bool) -> bool {
    let h = HWND(hwnd as _);
    let d: i32 = dark as i32;
    // SAFETY: DWM calls on this process's own window with correctly sized attribute values.
    unsafe {
        let _ = DwmSetWindowAttribute(
            h,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(20),
            &d as *const i32 as *const _,
            4,
        );
        if mica && has_mica() {
            let backdrop: i32 = 2; // DWMSBT_MAINWINDOW (Mica)
            let _ = DwmSetWindowAttribute(
                h,
                windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(38),
                &backdrop as *const i32 as *const _,
                4,
            );
            let m = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(h, &m);
            return true;
        }
    }
    false
}

/// The user's Windows display locale, such as "fr-FR". Empty if it cannot be read.
pub fn user_locale() -> String {
    let mut buf = [0u16; 85];
    // SAFETY: writes at most LOCALE_NAME_MAX_LENGTH wide characters into a local buffer.
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf) };
    if n <= 1 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(n - 1) as usize])
}
