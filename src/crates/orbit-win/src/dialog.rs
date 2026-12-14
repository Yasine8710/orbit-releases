//! Native message boxes.
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
    MB_YESNO,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// An information box with one OK button. Blocks until it is closed, so call it from a worker thread.
pub fn info(title: &str, message: &str, detail: &str) {
    let text = format!("{message}\n\n{detail}");
    let (t, m) = (wide(title), wide(&text));
    // SAFETY: both buffers are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(m.as_ptr()),
            PCWSTR(t.as_ptr()),
            MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND,
        );
    }
}

/// A Yes/No question with No as the default, so a stray Enter cannot answer it. Blocks; call it from a worker thread.
pub fn ask_yes_no(title: &str, message: &str, detail: &str) -> bool {
    let text = format!("{message}\n\n{detail}");
    let (t, m) = (wide(title), wide(&text));
    // SAFETY: both buffers are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(m.as_ptr()),
            PCWSTR(t.as_ptr()),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND,
        ) == IDYES
    }
}
