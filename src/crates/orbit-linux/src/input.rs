//! Mouse and keyboard for computer control. Built in #38 (XTest on X11, RemoteDesktop portal on Wayland).

pub fn glide(_x: i32, _y: i32) {}

pub fn click(_x: i32, _y: i32, _right: bool, _count: u32) {}

pub fn scroll(_n: i32) {}

pub fn type_text(_text: &str) {}

pub fn press_key(_combo: &str) -> Result<(), String> {
    Err("Computer control is not available on Linux yet.".into())
}

/// The app in front: (process name, is a password field). None until #38, which the agent treats as "unknown, stop".
pub fn foreground() -> Option<(String, bool)> {
    None
}
