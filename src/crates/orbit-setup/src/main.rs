//! Per-user installer and uninstaller for Orbit on Windows (see `setup.rs`). Linux uses packages instead (#41).
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod setup;

#[cfg(windows)]
fn main() {
    setup::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Orbit-RS-Setup is the Windows installer; on Linux install the AppImage or the .deb package.");
}
