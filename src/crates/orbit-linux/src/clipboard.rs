//! Clipboard on X11; Wayland apps share it with X11 through the desktop. Formats are X atoms, so a snapshot keeps every format the copying app offered.
use crate::xsel::{sel, snapshot as snap, Items};

/// The format id `text_to_item` uses (X: the UTF8_STRING atom). Kept for the same shape as Windows.
pub const CF_UNICODETEXT: u32 = 13;

/// Every format on the clipboard as (format id, bytes), for restoring it exactly.
pub type Snapshot = Vec<(u32, Vec<u8>)>;

pub fn snapshot() -> Snapshot {
    sel().map(|s| snap(s, s.clipboard)).unwrap_or_default()
}

/// Orbit offers these formats on the clipboard from now on (until something else is copied).
pub fn set(items: &[(u32, Vec<u8>)]) -> bool {
    sel().is_some_and(|s| s.own(s.clipboard, items.to_vec()))
}

/// Empties the clipboard: no owner, so a read returns nothing until an app copies.
pub fn clear() {
    if let Some(s) = sel() {
        s.own(s.clipboard, vec![]);
    }
}

pub fn restore(snap: &Snapshot) {
    if let Some(s) = sel() {
        s.own(s.clipboard, snap.clone());
    }
}

pub fn text_to_item(text: &str) -> (u32, Vec<u8>) {
    let utf8 = sel().map(|s| s.utf8).unwrap_or(CF_UNICODETEXT);
    (utf8, text.as_bytes().to_vec())
}

/// Text under every name apps ask for: UTF8_STRING (X11), text/plain;charset=utf-8 (GTK 4, Qt, browsers), STRING and TEXT.
fn text_items(text: &str) -> Items {
    let Some(s) = sel() else { return vec![] };
    [
        "UTF8_STRING",
        "text/plain;charset=utf-8",
        "text/plain",
        "STRING",
        "TEXT",
    ]
    .iter()
    .filter_map(|n| s.atom(n))
    .map(|a| (a, text.as_bytes().to_vec()))
    .collect()
}

pub fn set_text(text: &str) -> bool {
    sel().is_some_and(|s| s.own(s.clipboard, text_items(text)))
}

pub fn read_text() -> Option<String> {
    let s = sel()?;
    read_text_of(s, s.clipboard)
}

pub(crate) fn read_text_of(s: &crate::xsel::Sel, selection: u32) -> Option<String> {
    let timeout = std::time::Duration::from_millis(300);
    ["UTF8_STRING", "text/plain;charset=utf-8", "STRING"]
        .iter()
        .filter_map(|n| s.atom(n))
        .find_map(|t| s.read(selection, t, timeout))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .filter(|t| !t.is_empty())
}

/// A picture on the clipboard as PNG, the format Linux apps paste.
pub fn set_image(_rgba: &[u8], _width: u32, _height: u32, png: &[u8]) -> bool {
    let Some(s) = sel() else { return false };
    let Some(png_atom) = s.atom("image/png") else {
        return false;
    };
    s.own(s.clipboard, vec![(png_atom, png.to_vec())])
}
