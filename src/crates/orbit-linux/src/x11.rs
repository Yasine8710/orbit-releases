//! The X11 connection the screen, key and input modules share (pure-Rust x11rb, thread-safe). None without an X server:
//! a Wayland session without XWayland, or no display at all; the callers then fall back.
use std::sync::OnceLock;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

pub(crate) struct X {
    pub conn: RustConnection,
    pub root: Window,
}

pub(crate) fn x() -> Option<&'static X> {
    static C: OnceLock<Option<X>> = OnceLock::new();
    C.get_or_init(|| {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        Some(X { conn, root })
    })
    .as_ref()
}

impl X {
    pub fn atom(&self, name: &str) -> Option<Atom> {
        Some(
            self.conn
                .intern_atom(false, name.as_bytes())
                .ok()?
                .reply()
                .ok()?
                .atom,
        )
    }

    /// A 32-bit property of the root window, as numbers.
    pub fn root_cardinals(&self, name: &str) -> Option<Vec<u32>> {
        let atom = self.atom(name)?;
        let r = self
            .conn
            .get_property(
                false,
                self.root,
                atom,
                x11rb::protocol::xproto::AtomEnum::ANY,
                0,
                64,
            )
            .ok()?
            .reply()
            .ok()?;
        let v: Vec<u32> = r.value32()?.collect();
        Some(v)
    }
}
