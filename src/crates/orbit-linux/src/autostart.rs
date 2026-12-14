//! Start at login. Built in #29 (`~/.config/autostart/orbit.desktop`).

/// Turns start at login on or off. False: not built yet.
pub fn set(_enabled: bool) -> bool {
    false
}

/// True for a packaged install, where start at login applies. False until packages exist (#41).
pub fn is_installed_build() -> bool {
    false
}
