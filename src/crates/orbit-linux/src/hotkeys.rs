//! Global shortcuts on X11 (Windows: RegisterHotKey). A passive key grab on the root window, on Orbit's own connection, read
//! by one thread that blocks for events: registering is one round trip and a press reaches Orbit at once. The global-hotkey
//! crate polls every 50 ms and answers each register on that beat, which held the ring back 800 ms while it bound its keys.
use std::sync::{Mutex, OnceLock};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, Keycode, ModMask, Window};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

type Sink = Box<dyn Fn(u32) + Send + Sync>;

struct Entry {
    id: u32,
    code: Keycode,
    mods: u16,
    held: bool,
}

struct Keys {
    conn: RustConnection,
    root: Window,
}

static SINK: OnceLock<Sink> = OnceLock::new();
static ENTRIES: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

/// The modifiers a shortcut is made of; Caps Lock and Num Lock are ignored, as on Windows.
const MODS: u16 = 1 | 4 | 8 | 64; // Shift, Control, Mod1 (Alt), Mod4 (Super)
const LOCKS: [u16; 4] = [0, 2, 16, 2 | 16]; // none, Lock, Mod2 (Num Lock), both

fn keys() -> Option<&'static Keys> {
    static K: OnceLock<Option<Keys>> = OnceLock::new();
    K.get_or_init(|| {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        // Holding a key sends presses only, no release in between, so a held shortcut fires once.
        if conn
            .extension_information(xkb::X11_EXTENSION_NAME)
            .ok()?
            .is_some()
        {
            conn.xkb_use_extension(1, 0).ok()?.reply().ok()?;
            let flag = xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT;
            let _ = conn
                .xkb_per_client_flags(
                    xkb::ID::USE_CORE_KBD.into(),
                    flag,
                    flag,
                    0u32.into(),
                    0u32.into(),
                    0u32.into(),
                )
                .ok()?
                .reply();
        }
        Some(Keys { conn, root })
    })
    .as_ref()
}

/// Starts delivering presses: `sink` gets the id given to `register`.
pub fn start(sink: impl Fn(u32) + Send + Sync + 'static) {
    if SINK.set(Box::new(sink)).is_err() {
        return;
    }
    if crate::wayland::active() && crate::gnome::available() {
        crate::gnome::clear(); // what an Orbit that did not end properly left behind
    }
    let Some(k) = keys() else { return };
    std::thread::spawn(move || {
        while let Ok(ev) = k.conn.wait_for_event() {
            let fire = match ev {
                Event::KeyPress(e) => press(
                    &mut ENTRIES.lock().unwrap(),
                    e.detail,
                    u16::from(e.state) & MODS,
                ),
                Event::KeyRelease(e) => {
                    ENTRIES
                        .lock()
                        .unwrap()
                        .iter_mut()
                        .filter(|x| x.code == e.detail)
                        .for_each(|x| x.held = false);
                    None
                }
                _ => None,
            };
            if let Some(id) = fire {
                self::fire(id);
            }
        }
    });
}

pub(crate) fn fire(id: u32) {
    if let Some(sink) = SINK.get() {
        sink(id);
    }
}

/// A shortcut pressed while a Wayland app had the keyboard, passed on by `orbit --key <id>` (the desktop runs it).
pub(crate) fn remote(id: u32) {
    if GNOME.lock().unwrap().contains(&id) {
        crate::wayland::before_action();
        fire(id);
    }
}

/// Shortcuts the desktop holds for Orbit (GNOME on Wayland); the rest are X key grabs.
static GNOME: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// The shortcut a press belongs to, once per press (a held key does not repeat it).
fn press(entries: &mut [Entry], code: Keycode, mods: u16) -> Option<u32> {
    let e = entries
        .iter_mut()
        .find(|x| x.code == code && x.mods == mods)?;
    if e.held {
        return None;
    }
    e.held = true;
    Some(e.id)
}

/// Grabs `keysym` with `mods` (X modifier bits) for Orbit. Err when the key is not on the keyboard or another app holds it.
/// `global` keys work in every app at any time; the others only while Orbit shows something (ring, card, Esc). On Wayland
/// an X grab only hears keys while an X window has the keyboard: global keys become desktop shortcuts there, and Orbit takes
/// the keyboard while it shows something.
pub fn register(id: u32, mods: u16, keysym: u32, global: bool) -> Result<(), String> {
    if crate::wayland::active() && global && crate::gnome::available() {
        crate::gnome::bind(id, mods, keysym)?;
        GNOME.lock().unwrap().push(id);
        return Ok(());
    }
    grab(id, mods, keysym)?;
    if crate::wayland::active() && !global {
        crate::wayland::key_added(id, keysym);
    }
    Ok(())
}

fn grab(id: u32, mods: u16, keysym: u32) -> Result<(), String> {
    let k = keys().ok_or("No X display.")?;
    let code = *crate::keys::keycodes()
        .get(&keysym)
        .and_then(|c| c.first())
        .ok_or("That key is not on this keyboard.")?;
    for (i, lock) in LOCKS.iter().enumerate() {
        let grabbed = k
            .conn
            .grab_key(
                false,
                k.root,
                ModMask::from(mods | lock),
                code,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )
            .map_err(|e| e.to_string())?
            .check();
        if grabbed.is_err() {
            for l in &LOCKS[..i] {
                let _ = k.conn.ungrab_key(code, k.root, ModMask::from(mods | l));
            }
            let _ = k.conn.flush();
            return Err("That shortcut is used by another app.".into());
        }
    }
    ENTRIES.lock().unwrap().push(Entry {
        id,
        code,
        mods,
        held: false,
    });
    Ok(())
}

pub fn unregister(id: u32, global: bool) {
    {
        let mut gnome = GNOME.lock().unwrap();
        if let Some(i) = gnome.iter().position(|g| *g == id) {
            gnome.remove(i);
            return crate::gnome::unbind(id);
        }
    }
    if crate::wayland::active() && !global && ENTRIES.lock().unwrap().iter().any(|e| e.id == id) {
        crate::wayland::key_removed();
    }
    let mut entries = ENTRIES.lock().unwrap();
    let Some(i) = entries.iter().position(|e| e.id == id) else {
        return;
    };
    let e = entries.remove(i);
    if let Some(k) = keys() {
        for l in LOCKS {
            let _ = k.conn.ungrab_key(e.code, k.root, ModMask::from(e.mods | l));
        }
        let _ = k.conn.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_key_fires_once_and_mods_must_match() {
        let mut e = vec![Entry {
            id: 7,
            code: 65,
            mods: 4 | 8,
            held: false,
        }];
        assert_eq!(press(&mut e, 65, 4), None); // Ctrl alone is another shortcut
        assert_eq!(press(&mut e, 65, 4 | 8), Some(7));
        assert_eq!(press(&mut e, 65, 4 | 8), None); // auto-repeat while held
        e[0].held = false; // released
        assert_eq!(press(&mut e, 65, 4 | 8), Some(7));
    }
}
