//! Screen text. Built in #32 (Tesseract when installed).
pub use orbit_core::ocr_text::{tidy, OcrResult};

pub fn recognize_text(_png: &[u8]) -> OcrResult {
    OcrResult::NoEngine
}
