//! Selection capture and replace. Built in #31 (X11 PRIMARY selection, XTest Ctrl+C fallback) and #37 (Wayland).
use crate::uia::Uia;

pub struct Capture {
    pub uia: Uia,
}

impl Default for Capture {
    fn default() -> Self {
        Self::new()
    }
}

impl Capture {
    pub fn new() -> Capture {
        Capture { uia: Uia::new() }
    }

    pub fn warm_up(&self) {}

    /// The selected text. Empty until #31: Orbit then opens the paste box, as on Windows when nothing can be read.
    pub fn capture_selection(&self) -> String {
        String::new()
    }

    pub fn replace_selection(&self, _text: &str) {}
}
