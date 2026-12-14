//! Clipboard. Built in #31.

pub const CF_UNICODETEXT: u32 = 13;

/// Every format on the clipboard as (format id, bytes), for restoring it exactly.
pub type Snapshot = Vec<(u32, Vec<u8>)>;

pub fn snapshot() -> Snapshot {
    vec![]
}

pub fn set(_items: &[(u32, Vec<u8>)]) -> bool {
    false
}

pub fn clear() {}

pub fn restore(_snap: &Snapshot) {}

pub fn text_to_item(text: &str) -> (u32, Vec<u8>) {
    (CF_UNICODETEXT, text.as_bytes().to_vec())
}

pub fn set_text(_text: &str) -> bool {
    false
}

pub fn read_text() -> Option<String> {
    None
}

pub fn set_image(_rgba: &[u8], _width: u32, _height: u32, _png: &[u8]) -> bool {
    false
}
