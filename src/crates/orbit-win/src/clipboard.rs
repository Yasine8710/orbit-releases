//! Clipboard snapshot and restore, byte for byte, for every format kept in global memory.
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};

pub const CF_UNICODETEXT: u32 = 13;

/// Every readable format with its raw bytes.
pub type Snapshot = Vec<(u32, Vec<u8>)>;

/// GDI-handle formats are not global memory; Windows synthesizes them from CF_DIB / CF_UNICODETEXT.
fn is_handle_format(fmt: u32) -> bool {
    matches!(fmt, 2 | 3 | 9 | 14 | 0x0082 | 0x0083 | 0x008E)
}

struct Open;

impl Open {
    /// Another app may hold the clipboard for a moment; retry briefly.
    fn new() -> Option<Open> {
        for _ in 0..10 {
            // SAFETY: plain Win32 call; paired with CloseClipboard in Drop.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Open);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the clipboard was opened by this thread in `new`.
        let _ = unsafe { CloseClipboard() };
    }
}

pub fn snapshot() -> Snapshot {
    let mut snap = Vec::new();
    let Some(_open) = Open::new() else {
        return snap;
    };
    let mut fmt = 0;
    loop {
        // SAFETY: clipboard is open for the whole loop.
        fmt = unsafe { EnumClipboardFormats(fmt) };
        if fmt == 0 {
            break;
        }
        if is_handle_format(fmt) {
            continue;
        }
        // SAFETY: the handle is global memory owned by the clipboard; it is locked only while copied.
        unsafe {
            if let Ok(h) = GetClipboardData(fmt) {
                let g = HGLOBAL(h.0);
                let p = GlobalLock(g);
                if !p.is_null() {
                    let n = GlobalSize(g);
                    snap.push((fmt, std::slice::from_raw_parts(p as *const u8, n).to_vec()));
                    let _ = GlobalUnlock(g);
                }
            }
        }
    }
    snap
}

/// Replaces the clipboard content with `items`. An empty list just clears it.
pub fn set(items: &[(u32, Vec<u8>)]) -> bool {
    let Some(_open) = Open::new() else {
        return false;
    };
    // SAFETY: the clipboard is open; each allocation is handed to it, which then owns it.
    unsafe {
        if EmptyClipboard().is_err() {
            return false;
        }
        for (fmt, data) in items {
            let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else {
                continue;
            };
            let p = GlobalLock(g) as *mut u8;
            if p.is_null() {
                continue;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(g);
            let _ = SetClipboardData(*fmt, Some(HANDLE(g.0)));
        }
    }
    true
}

pub fn clear() {
    set(&[]);
}

pub fn restore(snap: &Snapshot) {
    set(snap);
}

pub fn text_to_item(text: &str) -> (u32, Vec<u8>) {
    let mut bytes: Vec<u8> = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    bytes.shrink_to_fit();
    (CF_UNICODETEXT, bytes)
}

/// Changes every time anything is copied, so a watcher can tell cheaply that there is something new.
pub fn sequence() -> u32 {
    // SAFETY: plain query.
    unsafe { GetClipboardSequenceNumber() }
}

/// True when the app that copied marked the content as not to be recorded (password managers do), so a history must skip it.
pub fn is_private() -> bool {
    let name: Vec<u16> = "ExcludeClipboardContentFromMonitorProcessing\0"
        .encode_utf16()
        .collect();
    // SAFETY: registers or looks up a format by a NUL-terminated name that outlives the call, then a plain availability query.
    unsafe {
        let f = RegisterClipboardFormatW(windows::core::PCWSTR(name.as_ptr()));
        f != 0 && IsClipboardFormatAvailable(f).is_ok()
    }
}

pub fn set_text(text: &str) -> bool {
    set(&[text_to_item(text)])
}

/// Plain text on the clipboard now, without copying every other format.
pub fn read_text() -> Option<String> {
    let _open = Open::new()?;
    // SAFETY: the clipboard is open; the global handle is locked only while the text is copied out.
    let bytes = unsafe {
        let h = GetClipboardData(CF_UNICODETEXT).ok()?;
        let g = HGLOBAL(h.0);
        let p = GlobalLock(g);
        if p.is_null() {
            return None;
        }
        let n = GlobalSize(g);
        let v = std::slice::from_raw_parts(p as *const u8, n).to_vec();
        let _ = GlobalUnlock(g);
        v
    };
    let units: Vec<u16> = bytes
        .chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|u| *u != 0)
        .collect();
    let s = String::from_utf16_lossy(&units);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// A picture for pasting: a device-independent bitmap (what older apps read) and a registered "PNG" format (what newer ones read).
pub fn set_image(rgba: &[u8], width: u32, height: u32, png: &[u8]) -> bool {
    let mut dib = Vec::with_capacity(40 + rgba.len());
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(width as i32).to_le_bytes());
    dib.extend_from_slice(&(height as i32).to_le_bytes()); // positive: rows run bottom to top
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&(rgba.len() as u32).to_le_bytes());
    dib.extend_from_slice(&[0u8; 16]);
    for row in (0..height as usize).rev() {
        for px in rgba[row * width as usize * 4..(row + 1) * width as usize * 4]
            .chunks(4)
            .filter(|p| p.len() == 4)
        {
            dib.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    // SAFETY: registers a format name; the returned id is just a number.
    let png_format = unsafe { RegisterClipboardFormatW(windows::core::w!("PNG")) };
    set(&[(8, dib), (png_format, png.to_vec())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_item_is_utf16_nul_terminated() {
        let (f, b) = text_to_item("A\u{645}");
        assert_eq!(f, CF_UNICODETEXT);
        assert_eq!(b, vec![0x41, 0, 0x45, 0x06, 0, 0]);
    }
}
