//! Opening links in the default browser, and starting a program the user picked.
use windows::core::{w, PCWSTR};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Opens an https link. Anything else is refused, so a page or a release can never make Orbit run a file.
pub fn open_url(url: &str) -> bool {
    if !url.starts_with("https://") {
        return false;
    }
    let u: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: the buffer is NUL-terminated and outlives the call.
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(u.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    r.0 as isize > 32
}

/// Starts the .exe at the full path `exe`, from its own folder, with no arguments. Anything else is refused.
/// ShellExecute rather than CreateProcess, so a program that needs administrator rights gets the usual prompt.
pub fn run_app(exe: &str) -> bool {
    let p = std::path::Path::new(exe);
    if !p.is_absolute() || !exe.to_ascii_lowercase().ends_with(".exe") {
        return false;
    }
    let wide = |s: &std::ffi::OsStr| -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        s.encode_wide().chain(std::iter::once(0)).collect()
    };
    let (file, dir) = (
        wide(p.as_os_str()),
        wide(p.parent().unwrap_or(p).as_os_str()),
    );
    // SAFETY: both buffers are NUL-terminated and outlive the call.
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR(dir.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    r.0 as isize > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_links_open() {
        assert!(!open_url("file:///C:/Windows/System32/calc.exe"));
        assert!(!open_url("http://example.com"));
        assert!(!open_url("calc.exe"));
    }

    #[test]
    fn only_a_full_path_to_an_exe_runs() {
        assert!(!run_app("calc.exe"));
        assert!(!run_app(r"C:\Windows\System32\cmd.bat"));
        assert!(!run_app("https://example.com"));
    }
}
