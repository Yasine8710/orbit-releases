//! Local time.
use windows::Win32::System::SystemInformation::GetLocalTime;

/// (year, month, day, hour, minute, second) in the user's time zone.
pub fn local_now() -> (u16, u16, u16, u16, u16, u16) {
    // SAFETY: returns a plain struct by value.
    let t = unsafe { GetLocalTime() };
    (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
