//! Linux layer: the same modules, functions and types as `orbit-win`, so `orbit-app` picks one with `cfg` and nothing else
//! changes. A function that is not built yet returns the "nothing there" value (no selection, no key, no picture), so the
//! app falls back the way it does on Windows when a call fails; it never panics. Empty on other systems.
#![cfg(target_os = "linux")]
pub mod autostart;
pub mod capture;
pub mod clipboard;
pub mod dialog;
pub mod fonts;
mod gnome;
pub mod hotkeys;
pub mod input;
pub mod instance;
pub mod keys;
pub mod ocr;
pub mod paths;
mod portal;
mod remote;
pub mod screen;
pub mod secrets;
pub mod shell;
pub mod shots;
pub mod theme;
pub mod time;
pub mod uia;
pub mod voices;
pub mod wayland;
pub mod webkit;
pub mod wheel;
mod x11;
mod xsel;
