//! Windows layer: clipboard, key sending, UI Automation and selection capture.
//! Replaces Orbit's persistent PowerShell key helper with direct calls. Empty on other systems (Linux: `orbit-linux`).
#![cfg(windows)]
pub mod autostart;
pub mod capture;
pub mod clipboard;
pub mod dialog;
pub mod input;
pub mod instance;
pub mod keys;
pub mod ocr;
pub mod paths;
pub mod screen;
pub mod secrets;
pub mod shell;
pub mod shots;
pub mod theme;
pub mod time;
pub mod uia;
pub mod wheel;
