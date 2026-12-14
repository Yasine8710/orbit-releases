//! Pointer and monitors. Built in #30 (X11) and #36 (Wayland).

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The monitor under a point: its work area (without panels) and the scale for sizing windows on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub work: Area,
    pub scale: f64,
}

// shortcut: one 1920x1080 monitor at 100% until #30 reads the real layout.
const FALLBACK: Area = Area {
    x: 0.0,
    y: 0.0,
    w: 1920.0,
    h: 1080.0,
};

pub fn cursor() -> (f64, f64) {
    (FALLBACK.w / 2.0, FALLBACK.h / 2.0)
}

pub fn monitor_at(_x: f64, _y: f64) -> Monitor {
    Monitor {
        work: FALLBACK,
        scale: 1.0,
    }
}

pub fn text_scale() -> f64 {
    1.0
}

pub fn primary() -> (Area, f64) {
    (FALLBACK, 1.0)
}
