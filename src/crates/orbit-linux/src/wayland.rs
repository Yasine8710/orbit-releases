//! Wayland sessions. Orbit's windows stay X11 windows (XWayland): they can be placed, and the desktop shares the clipboard and
//! the selection with X11. What X11 cannot see there is the pointer and the keyboard while a Wayland app has them, so two
//! windows nobody sees fetch them, only when they are needed:
//! - the shield, see-through and over every monitor, gets the pointer: where it is, and wheel and clicks while the ring is open;
//! - the holder, 1 pixel, has the keyboard while a ring or card is open, so its keys reach Orbit's normal key grabs.
use crate::keys;
use crate::uia::Uia;
use crate::x11::x;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// The true pointer position follows the shield after about 55 ms; without an answer the last known one is used.
const POINTER_WAIT: Duration = Duration::from_millis(150);
const FOCUS_WAIT: Duration = Duration::from_millis(400);
/// The card opens right after the ring closes: the keyboard is not handed back and forth in between.
const HANDOVER: Duration = Duration::from_millis(60);

struct Helper {
    conn: RustConnection,
    root: Window,
    shield: Window,
    holder: Window,
    active: Atom,
}

/// What was in front when the shortcut was pressed, before Orbit took the keyboard.
#[derive(Clone, Default)]
struct Front {
    /// An X11 app's window, or 0 for a Wayland app.
    window: u32,
    /// The Wayland app's name as accessibility gives it, to know a terminal.
    app: Option<String>,
}

static POINTER: Mutex<Option<(f64, f64)>> = Mutex::new(None);
static MOVED: Condvar = Condvar::new();
static SHIELD: AtomicBool = AtomicBool::new(false);
/// Short-lived keys (ring, card, Esc) registered now; the holder keeps the keyboard while there are any.
static KEYS: AtomicIsize = AtomicIsize::new(0);
static FOCUSED: AtomicBool = AtomicBool::new(false);
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
static TURN: AtomicU64 = AtomicU64::new(0);
static FRONT: Mutex<Option<Front>> = Mutex::new(None);
/// When the last desktop shortcut arrived.
static PRESSED: Mutex<Option<Instant>> = Mutex::new(None);
static ESCAPE: AtomicU32 = AtomicU32::new(0);
/// Keys that were down when the holder got the keyboard, until they are released.
static DOWN: Mutex<[u8; 32]> = Mutex::new([0; 32]);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// True in a Wayland session that also has XWayland.
pub fn active() -> bool {
    static A: OnceLock<bool> = OnceLock::new();
    *A.get_or_init(|| is_wayland(|n| std::env::var(n).ok()))
}

fn is_wayland(var: impl Fn(&str) -> Option<String>) -> bool {
    let set = |n: &str| var(n).is_some_and(|v| !v.is_empty());
    set("DISPLAY")
        && match var("XDG_SESSION_TYPE").as_deref() {
            Some("wayland") => true,
            Some("x11") => false,
            _ => set("WAYLAND_DISPLAY"),
        }
}

fn helper() -> Option<&'static Helper> {
    static H: OnceLock<Option<Helper>> = OnceLock::new();
    static READER: OnceLock<()> = OnceLock::new();
    let h: &'static Helper = H.get_or_init(open).as_ref()?;
    READER.get_or_init(|| {
        std::thread::spawn(move || read(h));
    });
    Some(h)
}

fn open() -> Option<Helper> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let s = conn.setup().roots.get(screen)?;
    let (root, w, h) = (s.root, s.width_in_pixels, s.height_in_pixels);
    let visual = s
        .allowed_depths
        .iter()
        .find(|d| d.depth == 32)?
        .visuals
        .iter()
        .find(|v| v.class == VisualClass::TRUE_COLOR)?
        .visual_id;
    let colormap = conn.generate_id().ok()?;
    conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual)
        .ok()?;
    let window = |w: u16, h: u16, unmanaged: bool, events: EventMask| -> Option<Window> {
        let id = conn.generate_id().ok()?;
        let aux = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .colormap(colormap)
            .override_redirect(u32::from(unmanaged))
            .event_mask(events);
        conn.create_window(
            32,
            id,
            root,
            0,
            0,
            w,
            h,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &aux,
        )
        .ok()?;
        Some(id)
    };
    let shield = window(
        w,
        h,
        true,
        EventMask::POINTER_MOTION | EventMask::BUTTON_PRESS,
    )?;
    let holder = window(
        1,
        1,
        false,
        EventMask::KEY_PRESS
            | EventMask::KEY_RELEASE
            | EventMask::FOCUS_CHANGE
            | EventMask::STRUCTURE_NOTIFY,
    )?;
    let atom = |n: &str| {
        Some(
            conn.intern_atom(false, n.as_bytes())
                .ok()?
                .reply()
                .ok()?
                .atom,
        )
    };
    let state = [
        atom("_NET_WM_STATE_SKIP_TASKBAR")?,
        atom("_NET_WM_STATE_SKIP_PAGER")?,
        atom("_NET_WM_STATE_ABOVE")?,
    ];
    let utility = [atom("_NET_WM_WINDOW_TYPE_UTILITY")?];
    let replace = PropMode::REPLACE;
    conn.change_property32(
        replace,
        holder,
        atom("_NET_WM_STATE")?,
        AtomEnum::ATOM,
        &state,
    )
    .ok()?;
    conn.change_property32(
        replace,
        holder,
        atom("_NET_WM_WINDOW_TYPE")?,
        AtomEnum::ATOM,
        &utility,
    )
    .ok()?;
    let motif = atom("_MOTIF_WM_HINTS")?; // no title bar
    conn.change_property32(replace, holder, motif, motif, &[2, 0, 0, 0, 0])
        .ok()?;
    conn.change_property8(
        replace,
        holder,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"Orbit",
    )
    .ok()?;
    conn.change_property8(
        replace,
        holder,
        AtomEnum::WM_CLASS,
        AtomEnum::STRING,
        b"orbit\0orbit\0",
    )
    .ok()?;
    let active = atom("_NET_ACTIVE_WINDOW")?;
    conn.flush().ok()?;
    Some(Helper {
        root,
        shield,
        holder,
        active,
        conn,
    })
}

fn read(h: &'static Helper) {
    while let Ok(ev) = h.conn.wait_for_event() {
        match ev {
            // The first event after the shield shows is an "enter" with X11's old position; the motion after it is the true one.
            Event::MotionNotify(e) => {
                *lock(&POINTER) = Some((e.root_x.into(), e.root_y.into()));
                MOVED.notify_all();
            }
            // Wheel and armed clicks are taken by the ring's grab before they get here: this is a click away from the ring.
            Event::ButtonPress(e) if e.detail == 1 => {
                crate::hotkeys::fire(ESCAPE.load(SeqCst));
            }
            Event::MapNotify(e) if e.window == h.holder => {
                let data = [2u32, 0, 0, 0, 0]; // source 2: a direct user action, which window managers obey
                let ev = ClientMessageEvent::new(32, h.holder, h.active, data);
                let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
                let _ = h.conn.send_event(false, h.root, mask, ev);
                let _ = h.conn.flush();
            }
            Event::FocusIn(_) => {
                *lock(&DOWN) = keys::keymap().unwrap_or([0; 32]);
                FOCUSED.store(true, SeqCst);
            }
            Event::FocusOut(e) if e.mode == NotifyMode::NORMAL => FOCUSED.store(false, SeqCst),
            Event::KeyRelease(e) => {
                lock(&DOWN)[usize::from(e.detail / 8)] &= !(1 << (e.detail % 8))
            }
            // A key Orbit did not ask for: the user is typing, so the app gets its keyboard back, and that key with it. Not
            // typing: a key still held from before (a held shortcut repeats) or a chord with Ctrl, Alt or Super.
            Event::KeyPress(e)
                if !keys::is_modifier(e.detail)
                    && !keys::down_in(&lock(&DOWN), e.detail)
                    && u16::from(e.state) & (4 | 8 | 64) == 0 =>
            {
                show_holder(h, false);
                let shift = u16::from(e.state) & 1 != 0;
                if let Some(sym) = keys::keysym_of(e.detail, shift) {
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(80)); // the desktop gives the focus back first
                        crate::portal::press(&[sym]);
                    });
                }
            }
            _ => {}
        }
    }
}

fn show_holder(h: &Helper, on: bool) {
    if on {
        *lock(&ASKED) = Some(Instant::now());
        let _ = h.conn.map_window(h.holder);
    } else {
        FOCUSED.store(false, SeqCst);
        let _ = h.conn.unmap_window(h.holder);
        // ICCCM withdrawal: also tell the window manager directly, or GNOME keeps the keyboard on the hidden window.
        let ev = UnmapNotifyEvent {
            response_type: UNMAP_NOTIFY_EVENT,
            sequence: 0,
            event: h.root,
            window: h.holder,
            from_configure: false,
        };
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let _ = h.conn.send_event(false, h.root, mask, ev);
    }
    let _ = h.conn.flush();
}

fn show_shield(h: &Helper, on: bool) {
    if on {
        let above = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
        // The monitors may have changed since it was made.
        let size = h
            .conn
            .get_geometry(h.root)
            .ok()
            .and_then(|c| c.reply().ok());
        let aux = match size {
            Some(g) => above.width(u32::from(g.width)).height(u32::from(g.height)),
            None => above,
        };
        let _ = h.conn.configure_window(h.shield, &aux);
        let _ = h.conn.map_window(h.shield);
    } else {
        let _ = h.conn.unmap_window(h.shield);
    }
    let _ = h.conn.flush();
}

/// Called when a shortcut arrives, before Orbit shows anything: notes the app in front, and finds
/// the pointer.
pub fn before_action() {
    *lock(&PRESSED) = Some(Instant::now());
    let window = keys::grab_foreground() as u32;
    let app = (window == 0).then(|| std::thread::spawn(|| Uia::new().active_app()));
    locate();
    let app = app.and_then(|t| t.join().ok().flatten());
    *lock(&FRONT) = Some(Front { window, app });
}

fn locate() {
    let Some(h) = helper() else { return };
    if SHIELD.load(SeqCst) {
        return; // already following the pointer
    }
    let mut at = lock(&POINTER);
    let last = at.take();
    show_shield(h, true);
    let (mut at, _) = MOVED
        .wait_timeout_while(at, POINTER_WAIT, |p| p.is_none())
        .unwrap_or_else(|p| p.into_inner());
    if at.is_none() {
        *at = last;
    }
    drop(at);
    if !SHIELD.load(SeqCst) {
        show_shield(h, false);
    }
}

/// The pointer, when X11 itself cannot be trusted for it.
pub fn pointer() -> Option<(f64, f64)> {
    *lock(&POINTER)
}

/// Keeps the shield up while the ring is open, so wheel and clicks reach Orbit from anywhere.
pub fn catch_mouse(on: bool) {
    if SHIELD.swap(on, SeqCst) != on {
        if let Some(h) = helper() {
            show_shield(h, on);
        }
    }
}

/// One more (or one fewer) short-lived key. The keyboard is held from the first to the last.
pub fn key_added(id: u32, keysym: u32) {
    if keysym == 0xff1b {
        ESCAPE.store(id, SeqCst);
    }
    if KEYS.fetch_add(1, SeqCst) == 0 {
        TURN.fetch_add(1, SeqCst); // cancels a hand-back that is still waiting
        if let Some(h) = helper() {
            // An X11 window with the keyboard (an X11 app, Orbit's chat or tour) lets X grabs hear keys already.
            if !FOCUSED.load(SeqCst) && keys::grab_foreground() == 0 {
                show_holder(h, true);
            }
        }
    }
}

pub fn key_removed() {
    if KEYS.fetch_sub(1, SeqCst) != 1 {
        return;
    }
    let turn = TURN.fetch_add(1, SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(HANDOVER);
        if TURN.load(SeqCst) == turn && KEYS.load(SeqCst) <= 0 {
            if let Some(h) = helper() {
                show_holder(h, false);
            }
        }
    });
}

/// Whether X11 knows the keys that are down. `None` while the keyboard is on its way to Orbit: nothing can be said yet.
pub fn keyboard_known() -> Option<bool> {
    if FOCUSED.load(SeqCst) {
        return Some(true);
    }
    let waiting = KEYS.load(SeqCst) > 0 && lock(&ASKED).is_some_and(|t| t.elapsed() < FOCUS_WAIT);
    (!waiting).then_some(false)
}

/// Runs `f` with the keyboard back in the app the user was in, once the shortcut's own keys are up (they would change what
/// `f` sends). The holder takes it again afterwards if Orbit still needs its keys.
pub fn in_app<T>(f: impl FnOnce() -> T) -> T {
    let Some(h) = helper() else { return f() };
    // Right after a shortcut its keys may still be down, which X11 sees only while Orbit has the keyboard.
    let recent = lock(&PRESSED).is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
    if recent && !FOCUSED.load(SeqCst) {
        show_holder(h, true);
        let until = Instant::now() + FOCUS_WAIT;
        while !FOCUSED.load(SeqCst) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let until = Instant::now() + Duration::from_millis(700);
    while FOCUSED.load(SeqCst) && keys::any_modifier_down() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    show_holder(h, false);
    std::thread::sleep(Duration::from_millis(80)); // the desktop gives the focus back to the app
    let out = f();
    if KEYS.load(SeqCst) > 0 {
        std::thread::sleep(Duration::from_millis(60)); // the app gets the sent keys first
        show_holder(h, true);
    }
    out
}

/// The X11 window that was in front when the shortcut was pressed; 0 for a Wayland app.
pub fn front_window() -> u32 {
    lock(&FRONT).as_ref().map_or(0, |f| f.window)
}

/// The name of the Wayland app in front. `None` when it tells nothing.
pub fn front_app() -> Option<String> {
    lock(&FRONT).as_ref().and_then(|f| f.app.clone())
}

/// An overlay that refuses the keyboard must not offer to take it either (WM_TAKE_FOCUS): GNOME would then pick it when Orbit
/// hands the keyboard back, and leave it with no window instead of the app the user was in. Wayland only.
pub fn never_take_focus(window: u32) {
    let Some(x) = x().filter(|_| active()) else {
        return;
    };
    let (Some(protocols), Some(delete), Some(ping)) = (
        x.atom("WM_PROTOCOLS"),
        x.atom("WM_DELETE_WINDOW"),
        x.atom("_NET_WM_PING"),
    ) else {
        return;
    };
    let _ = x.conn.change_property32(
        PropMode::REPLACE,
        window,
        protocols,
        AtomEnum::ATOM,
        &[delete, ping],
    );
    let _ = x.conn.flush();
}

/// Tells GTK to use XWayland. Call before GTK starts.
pub fn prepare() {
    if active() && x().is_some() {
        // Edition 2021: set_var is safe; no other thread exists yet.
        std::env::set_var("GDK_BACKEND", "x11");
    }
}

#[cfg(test)]
mod tests {
    use super::is_wayland;

    #[test]
    fn a_wayland_session_is_known_by_its_type_then_by_its_display() {
        let env = |v: &'static [(&str, &str)]| {
            is_wayland(move |n| v.iter().find(|(k, _)| *k == n).map(|(_, v)| v.to_string()))
        };
        assert!(env(&[("DISPLAY", ":0"), ("XDG_SESSION_TYPE", "wayland")]));
        assert!(env(&[("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "wayland-0")]));
        assert!(!env(&[
            ("DISPLAY", ":0"),
            ("XDG_SESSION_TYPE", "x11"),
            ("WAYLAND_DISPLAY", "wayland-0")
        ]));
        assert!(!env(&[("DISPLAY", ":0")]));
        assert!(!env(&[("XDG_SESSION_TYPE", "wayland")])); // no XWayland
    }
}
