//! Mouse wheel (and, once armed, left click) for the ring while it is open, on X11 and, through the Wayland shield, on Wayland.
//! The ring window is click-through, so it never sees the mouse. A passive grab on the root window for the wheel buttons
//! (4 and 5) delivers them to Orbit, not to the app under the pointer, only while the ring is open: the same rule as the
//! Windows hook. The grab lives on its own connection, read by one thread; it ends when the ring closes or Orbit exits.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ButtonIndex, ConnectionExt as _, EventMask, GrabMode, ModMask, Window,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

/// The open menu's rectangle in screen pixels. Same shape as on Windows; Linux keeps the ring click-through, so it is unused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub enum MouseEv {
    /// Wheel delta: positive is away from the user (up), 120 per notch.
    Wheel(i32),
    /// Left button released while clicks are captured.
    Click,
    /// A click outside the open menu. Windows only: on Linux the menu stays click-through and closes with Esc or its timer.
    Dismiss,
    /// The floating selection button and the mouse shortcut are Windows only: Linux never sends these three.
    DismissBadge,
    QuickOpen(i32, i32),
    SelectionCandidate(i32, i32, bool),
    /// Windows only (Hold right button); never sent on Linux.
    HoldRelease,
}

/// The mouse shortcut choices, as on Windows. Linux hides the setting and ignores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerMode {
    Off,
    AltRight,
    CtrlRight,
    Middle,
    RightHold,
}

type Sink = Box<dyn Fn(MouseEv) + Send>;

struct Grab {
    conn: RustConnection,
    root: Window,
}

static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static CLICKS: AtomicBool = AtomicBool::new(false);
static DOWN: AtomicBool = AtomicBool::new(false);

/// The grab connection and its reader thread, made on first use.
fn grab() -> Option<&'static Grab> {
    static G: OnceLock<Option<Grab>> = OnceLock::new();
    static READER: OnceLock<()> = OnceLock::new();
    let g: &'static Grab = G
        .get_or_init(|| {
            let (conn, screen) = x11rb::connect(None).ok()?;
            let root = conn.setup().roots.get(screen)?.root;
            Some(Grab { conn, root })
        })
        .as_ref()?;
    READER.get_or_init(|| {
        std::thread::spawn(move || read(g));
    });
    Some(g)
}

fn read(g: &'static Grab) {
    while let Ok(ev) = g.conn.wait_for_event() {
        match ev {
            Event::ButtonPress(e) if e.detail == 4 => send(MouseEv::Wheel(120)),
            Event::ButtonPress(e) if e.detail == 5 => send(MouseEv::Wheel(-120)),
            Event::ButtonPress(e) if e.detail == 1 => DOWN.store(true, Ordering::SeqCst),
            // Only a release whose press was taken: a press the app already saw keeps its release.
            Event::ButtonRelease(e) if e.detail == 1 && DOWN.swap(false, Ordering::SeqCst) => {
                send(MouseEv::Click)
            }
            _ => {}
        }
    }
}

fn send(ev: MouseEv) {
    if let Some(f) = SINK.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        f(ev);
    }
}

fn set_grab(g: &Grab, button: ButtonIndex, on: bool) {
    if on {
        let _ = g.conn.grab_button(
            false,
            g.root,
            EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            button,
            ModMask::ANY,
        );
    } else {
        let _ = g.conn.ungrab_button(button, g.root, ModMask::ANY);
    }
}

/// Where mouse events go from now on. The selection button and the mouse shortcut are Windows only and ignored here.
/// The sink must return fast (post an event, nothing more).
pub fn configure(
    _selection_button: bool,
    _trigger: TriggerMode,
    _hold_ms: u32,
    sink: impl Fn(MouseEv) + Send + 'static,
) {
    *SINK.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(sink));
}

/// No floating selection button on Linux.
pub fn set_badge_rect(_rect: Option<RectI>) {}

/// The menu opened (take the wheel) or closed (give it back). Linux keeps the menu click-through, so `bounds` is unused.
pub fn set_ring_active(active: bool, _bounds: Option<RectI>) {
    release();
    if active {
        start();
    }
}

fn start() {
    let Some(g) = grab() else { return }; // no X: no wheel; the keys still work
    crate::wayland::catch_mouse(crate::wayland::active()); // over a Wayland app the grab hears nothing
    set_grab(g, ButtonIndex::M4, true);
    set_grab(g, ButtonIndex::M5, true);
    let _ = g.conn.flush();
}

/// From now on left clicks are swallowed too and reported as `MouseEv::Click`.
pub fn arm_click() {
    if let Some(g) = grab() {
        if SINK.lock().unwrap_or_else(|p| p.into_inner()).is_some() {
            CLICKS.store(true, Ordering::SeqCst);
            set_grab(g, ButtonIndex::M1, true);
            let _ = g.conn.flush();
        }
    }
}

/// Clicks reach the apps again. Called when the pointer moves onto another action, which needs a ring that takes the
/// mouse; on Linux it only undoes `arm_click`.
pub fn disarm_click() {
    if let Some(g) = grab() {
        set_grab(g, ButtonIndex::M1, false);
        let _ = g.conn.flush();
    }
    CLICKS.store(false, Ordering::SeqCst);
    DOWN.store(false, Ordering::SeqCst);
}

/// Gives the wheel and clicks back to the apps; the sink stays for the next time the menu opens.
fn release() {
    if let Some(g) = grab() {
        for b in [ButtonIndex::M4, ButtonIndex::M5, ButtonIndex::M1] {
            set_grab(g, b, false);
        }
        let _ = g.conn.flush();
    }
    crate::wayland::catch_mouse(false);
    CLICKS.store(false, Ordering::SeqCst);
    DOWN.store(false, Ordering::SeqCst);
}

/// At exit: release everything and drop the sink.
pub fn stop() {
    release();
    *SINK.lock().unwrap_or_else(|p| p.into_inner()) = None;
}
