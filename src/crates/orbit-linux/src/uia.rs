//! Accessibility reads (Windows: UI Automation). Built in #31 with AT-SPI: password fields, and selections on Wayland.
use std::time::Duration;

#[derive(Default)]
pub struct Uia;

impl Uia {
    pub fn new() -> Uia {
        Uia
    }

    pub fn read(&self, _timeout: Duration) -> String {
        String::new()
    }

    /// Until AT-SPI is read, every field counts as a password field, so the agent never types blind.
    pub fn password_at(&self, _x: i32, _y: i32) -> bool {
        true
    }

    pub fn password_focused(&self) -> bool {
        true
    }
}
