//! One running Orbit. Built in #27 (Unix socket in `$XDG_RUNTIME_DIR`, also used by `orbit --ask`).

/// True when this process is the only Orbit.
pub fn claim() -> bool {
    true
}

pub fn serve(_on_ask: impl Fn() + Send + 'static) {}
