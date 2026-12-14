//! Screen capture. Built in #32 (X11) and #37 (Wayland portal).
pub use orbit_core::shot::Shot;

pub fn capture_all() -> Vec<Shot> {
    vec![]
}

pub fn capture_primary() -> Option<Shot> {
    None
}
