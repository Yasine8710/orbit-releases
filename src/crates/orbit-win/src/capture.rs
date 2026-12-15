//! Selection capture and replace. UI Automation first (clipboard untouched), else Ctrl+C with the clipboard restored.
use crate::{clipboard, keys, uia::Uia};
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(25);
const TIMEOUT: Duration = Duration::from_millis(600);
/// Apps that answer slower than this are read through the clipboard instead.
const UIA_TIMEOUT: Duration = Duration::from_millis(400);
/// Let the target app read the clipboard before it is restored.
const PASTE_SETTLE: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct Capture {
    pub uia: Uia,
}

impl Capture {
    pub fn new() -> Capture {
        Capture::default()
    }

    /// Starts the automation engine now so the first capture does not pay for it.
    pub fn warm_up(&self) {
        let _ = self.uia.read(Duration::from_secs(2));
    }

    /// Returns the selected text, or "" if nothing could be captured.
    pub fn capture_selection(&self) -> String {
        let read = self.uia.read(UIA_TIMEOUT);
        if !read.trim().is_empty() {
            return read;
        }
        self.copy_with_restore(TIMEOUT)
    }

    /// Reads selection near `(x, y)` for the floating badge: tries UIA first, then falls back to a quick Ctrl+C when allowed.
    pub fn capture_selection_at(&self, x: i32, y: i32, allow_clipboard: bool) -> String {
        let read = self.uia.read_at(x, y, Duration::from_millis(260));
        if !read.trim().is_empty() {
            return read;
        }
        if !allow_clipboard
            || self
                .uia
                .is_explicitly_password(x, y, Duration::from_millis(80))
        {
            return String::new();
        }
        self.copy_with_restore(Duration::from_millis(220))
    }

    fn copy_with_restore(&self, timeout: Duration) -> String {
        let saved = clipboard::snapshot();
        clipboard::clear();
        keys::send_copy();
        let deadline = Instant::now() + timeout;
        let mut out = String::new();
        while Instant::now() < deadline {
            if let Some(t) = clipboard::read_text() {
                out = t;
                break;
            }
            std::thread::sleep(POLL);
        }
        clipboard::restore(&saved);
        out
    }

    /// Pastes `text` over the still-selected text in the focused app, then restores the clipboard.
    pub fn replace_selection(&self, text: &str) {
        let saved = clipboard::snapshot();
        clipboard::set_text(text);
        keys::send_paste();
        std::thread::sleep(PASTE_SETTLE);
        clipboard::restore(&saved);
    }
}
