//! Key sending and key state. Built in #30 and #31: the Windows virtual-key codes `orbit-core` uses are mapped to X11 keys.

pub fn is_down(_vk: u16) -> bool {
    false
}

pub fn send_copy() {}

pub fn send_paste() {}

/// True while at least one key of every group is down. False until built: a hold shortcut then reads "released".
pub fn held(_groups: &[&[u16]]) -> bool {
    false
}

pub fn grab_foreground() -> isize {
    0
}

pub fn restore_foreground(_window: isize) {}
