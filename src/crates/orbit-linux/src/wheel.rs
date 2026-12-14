//! Mouse wheel and click for the ring while it is open. Built in #30.

pub enum MouseEv {
    /// Wheel delta: positive is away from the user (up), 120 per notch.
    Wheel(i32),
    /// Left button released while clicks are captured.
    Click,
}

pub fn start(_sink: impl Fn(MouseEv) + 'static) {}

pub fn capture_clicks() {}

pub fn stop() {}
