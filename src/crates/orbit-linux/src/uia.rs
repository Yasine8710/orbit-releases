//! Accessibility reads (Windows: UI Automation), over AT-SPI on the accessibility bus. Unknown counts as a password field, as on Windows.
use gio::glib::{Variant, VariantTy};
use gio::prelude::*;
use std::sync::OnceLock;
use std::time::Duration;

const ROLE_PASSWORD_TEXT: u32 = 40;
const ROLE_DOCUMENT_WEB: u32 = 95;
const STATE_ACTIVE: u32 = 1;
const STATE_FOCUSED: u32 = 12;
const STATE_SHOWING: u32 = 25;
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const COMPONENT: &str = "org.a11y.atspi.Component";
const COLLECTION: &str = "org.a11y.atspi.Collection";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const A11Y_STATUS: &str = "org.a11y.Status";
const NULL_PATH: &str = "/org/a11y/atspi/null";
/// Screen coordinates, the only kind the agent has.
const SCREEN: u32 = 0;

#[derive(Default)]
pub struct Uia;

/// An accessible object: the app's bus name and the object's path.
type Obj = (String, String);

fn bus() -> Option<&'static gio::DBusConnection> {
    static BUS: OnceLock<Option<gio::DBusConnection>> = OnceLock::new();
    BUS.get_or_init(|| {
        let addr = crate::theme::session_bus()?
            .call_sync(
                Some("org.a11y.Bus"),
                "/org/a11y/bus",
                "org.a11y.Bus",
                "GetAddress",
                None,
                Some(VariantTy::new("(s)").ok()?),
                gio::DBusCallFlags::NONE,
                1000,
                gio::Cancellable::NONE,
            )
            .ok()?
            .child_value(0)
            .str()?
            .to_owned();
        let flags = gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
            | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
        gio::DBusConnection::for_address_sync(&addr, flags, None, gio::Cancellable::NONE).ok()
    })
    .as_ref()
}

fn call(o: &Obj, iface: &str, method: &str, args: Option<Variant>, reply: &str) -> Option<Variant> {
    // A hung app must not hold the agent: 500 ms per call.
    bus()?
        .call_sync(
            Some(&o.0),
            &o.1,
            iface,
            method,
            args.as_ref(),
            Some(VariantTy::new(reply).ok()?),
            gio::DBusCallFlags::NONE,
            500,
            gio::Cancellable::NONE,
        )
        .ok()
}

fn obj_of(v: &Variant) -> Option<Obj> {
    let (name, path) = (
        v.child_value(0).str()?.to_owned(),
        v.child_value(1).str()?.to_owned(),
    );
    (path != NULL_PATH && !name.is_empty()).then_some((name, path))
}

fn children(o: &Obj) -> Vec<Obj> {
    let Some(v) = call(o, ACCESSIBLE, "GetChildren", None, "(a(so))") else {
        return vec![];
    };
    v.child_value(0).iter().filter_map(|c| obj_of(&c)).collect()
}

fn states(o: &Obj) -> u64 {
    call(o, ACCESSIBLE, "GetState", None, "(au)")
        .map(|v| {
            bits(
                &v.child_value(0)
                    .iter()
                    .filter_map(|n| n.get::<u32>())
                    .collect::<Vec<_>>(),
            )
        })
        .unwrap_or(0)
}

/// AT-SPI sends the state set as two 32-bit words, low word first.
fn bits(words: &[u32]) -> u64 {
    words.first().copied().unwrap_or(0) as u64 | (words.get(1).copied().unwrap_or(0) as u64) << 32
}

fn has(set: u64, state: u32) -> bool {
    set & (1 << state) != 0
}

fn role(o: &Obj) -> Option<u32> {
    call(o, ACCESSIBLE, "GetRole", None, "(u)")?
        .child_value(0)
        .get()
}

/// Every app window on screen, the active one first, with whether it is active.
fn windows() -> Vec<(Obj, bool)> {
    let root = (
        "org.a11y.atspi.Registry".to_owned(),
        "/org/a11y/atspi/accessible/root".to_owned(),
    );
    let mut wins: Vec<(Obj, bool)> = children(&root)
        .iter()
        // GNOME draws the title bars of X11 apps in a process of its own, with an "active" window for each.
        .filter(|a| name(a).as_deref() != Some("mutter-x11-frames"))
        .flat_map(children)
        .map(|w| {
            let s = states(&w);
            (w, s)
        })
        .filter(|(_, s)| has(*s, STATE_SHOWING))
        .map(|(w, s)| (w, has(s, STATE_ACTIVE)))
        .collect();
    wins.sort_by_key(|(_, active)| !active);
    wins
}

fn name(o: &Obj) -> Option<String> {
    let args = (ACCESSIBLE, "Name").to_variant();
    let v = call(o, PROPERTIES, "Get", Some(args), "(v)")?;
    v.child_value(0).as_variant()?.get()
}

/// The objects under a point, from the window down to the deepest one.
fn path_at(win: &Obj, x: i32, y: i32) -> Option<Vec<Obj>> {
    let inside = call(
        win,
        COMPONENT,
        "Contains",
        Some((x, y, SCREEN).to_variant()),
        "(b)",
    )?
    .child_value(0)
    .get::<bool>()?;
    if !inside {
        return None;
    }
    let mut path = vec![win.clone()];
    for _ in 0..64 {
        match call(
            path.last()?,
            COMPONENT,
            "GetAccessibleAtPoint",
            Some((x, y, SCREEN).to_variant()),
            "((so))",
        )
        .and_then(|v| obj_of(&v.child_value(0)))
        {
            Some(next) if !path.contains(&next) => path.push(next),
            _ => break,
        }
    }
    Some(path)
}

/// The focused object inside a window. Most toolkits answer in one call. GTK 4 cannot and Firefox leaves out its web
/// pages, so there the tree is walked, and the objects around the focused one come along (a GTK 4 password box holds the text
/// field that has the focus).
fn focused_in(win: &Obj) -> Option<Vec<Obj>> {
    let set = 1u64 << STATE_FOCUSED;
    let all = 1i32.to_variant(); // match everything listed; 0 is "invalid" and matches nothing
    let rule = Variant::tuple_from_iter([
        vec![set as i32, (set >> 32) as i32].to_variant(),
        all.clone(),
        std::collections::HashMap::<String, String>::new().to_variant(),
        all.clone(),
        Vec::<i32>::new().to_variant(),
        all.clone(),
        Vec::<String>::new().to_variant(),
        all,
        false.to_variant(),
    ]);
    let args = Variant::tuple_from_iter([
        rule,
        1u32.to_variant(), // in tree order; 0 is "invalid" here too
        1i32.to_variant(),
        true.to_variant(),
    ]);
    call(win, COLLECTION, "GetMatches", Some(args), "(a(so))")
        .and_then(|v| v.child_value(0).iter().find_map(|c| obj_of(&c)))
        .map(|o| vec![o])
        .or_else(|| walk(vec![win.clone()], &mut 2000))
}

/// Depth first through what is on screen, at most `left` objects.
fn walk(path: Vec<Obj>, left: &mut usize) -> Option<Vec<Obj>> {
    for c in children(path.last()?) {
        if *left == 0 || path.len() > 60 {
            return None;
        }
        *left -= 1;
        let s = states(&c);
        let mut next = path.clone();
        next.push(c);
        if has(s, STATE_FOCUSED) {
            // A web page counts as focused together with the field in it.
            return walk(next.clone(), left).or(Some(next));
        }
        if has(s, STATE_SHOWING) {
            if let Some(found) = walk(next, left) {
                return Some(found);
            }
        }
    }
    None
}

/// Whether the path ends in a password box. None when that could not be read.
fn any_password(path: Vec<Obj>) -> Option<bool> {
    for o in &path {
        if role(o)? == ROLE_PASSWORD_TEXT {
            return Some(true);
        }
    }
    let end = path.last()?;
    // Firefox reports only the page when its field had the focus before accessibility came on: any password box in it counts.
    if role(end)? == ROLE_DOCUMENT_WEB {
        return holds_password(end, &mut 2000);
    }
    Some(false)
}

/// A password box on screen inside `o`. None when there is too much to look through.
fn holds_password(o: &Obj, left: &mut usize) -> Option<bool> {
    for c in children(o) {
        *left = left.checked_sub(1)?;
        if role(&c)? == ROLE_PASSWORD_TEXT
            || (has(states(&c), STATE_SHOWING) && holds_password(&c, left)?)
        {
            return Some(true);
        }
    }
    Some(false)
}

/// Browsers and LibreOffice describe their windows only while the desktop says an assistive program is running. The agent
/// holds this while it works, or it could not tell a text field from a password box there.
pub struct Awake(bool);

impl Awake {
    pub fn new() -> Awake {
        let was_on = status("Get", (A11Y_STATUS, "IsEnabled").to_variant())
            .and_then(|v| v.child_value(0).as_variant()?.get::<bool>())
            .unwrap_or(true);
        if !was_on {
            set_enabled(true);
        }
        Awake(!was_on)
    }
}

fn set_enabled(on: bool) {
    status(
        "Set",
        (A11Y_STATUS, "IsEnabled", on.to_variant()).to_variant(),
    );
}

fn status(method: &str, args: Variant) -> Option<Variant> {
    crate::theme::session_bus()?
        .call_sync(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            PROPERTIES,
            method,
            Some(&args),
            None,
            gio::DBusCallFlags::NONE,
            500,
            gio::Cancellable::NONE,
        )
        .ok()
}

impl Default for Awake {
    fn default() -> Awake {
        Awake::new()
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if self.0 {
            set_enabled(false); // the desktop keeps this setting, so it goes back to what the user had
        }
    }
}

impl Uia {
    pub fn new() -> Uia {
        Uia
    }

    /// The name of the app whose window is active ("gnome-terminal-server", "gedit"). None when accessibility is off.
    pub fn active_app(&self) -> Option<String> {
        let (win, _) = windows().into_iter().find(|(_, active)| *active)?;
        let app = call(&win, ACCESSIBLE, "GetApplication", None, "((so))")
            .and_then(|v| obj_of(&v.child_value(0)))?;
        name(&app)
    }

    /// The process of the app whose window is active, from its connection to the accessibility bus.
    pub fn active_pid(&self) -> Option<u32> {
        let (win, _) = windows().into_iter().find(|(_, active)| *active)?;
        bus()?
            .call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetConnectionUnixProcessID",
                Some(&(win.0.as_str(),).to_variant()),
                Some(VariantTy::new("(u)").ok()?),
                gio::DBusCallFlags::NONE,
                500,
                gio::Cancellable::NONE,
            )
            .ok()?
            .child_value(0)
            .get::<u32>()
    }

    /// Selections come from PRIMARY or the clipboard, on X11 and Wayland alike.
    pub fn read(&self, _timeout: Duration) -> String {
        String::new()
    }

    /// Whether the element at a screen point is a password box (true also when unknown).
    pub fn password_at(&self, x: i32, y: i32) -> bool {
        windows()
            .iter()
            .find_map(|(w, _)| path_at(w, x, y))
            .and_then(any_password)
            .unwrap_or(true)
    }

    /// Whether the element with keyboard focus is a password box (true also when unknown).
    pub fn password_focused(&self) -> bool {
        windows()
            .iter()
            .filter(|(_, active)| *active)
            .find_map(|(w, _)| focused_in(w))
            .and_then(any_password)
            .unwrap_or(true)
    }

    /// The front window's controls as text for the model. Not built on Linux yet: empty, so computer control looks at
    /// a screenshot instead, as before.
    pub fn controls(&self, _timeout: Duration) -> Vec<Control> {
        vec![]
    }
}

/// Same shape as on Windows: what a control is, its name and its rectangle in physical pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub kind: &'static str,
    pub name: String,
    pub rect: (i32, i32, i32, i32),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_words_become_one_set() {
        let set = bits(&[1 << STATE_FOCUSED | 1 << STATE_SHOWING, 1]);
        assert!(has(set, STATE_FOCUSED) && has(set, STATE_SHOWING) && has(set, 32));
        assert!(!has(set, STATE_ACTIVE));
        assert_eq!(bits(&[]), 0);
    }

    #[test]
    fn null_objects_are_dropped() {
        let v = |n: &str, p: &str| {
            Variant::tuple_from_iter([
                n.to_variant(),
                Variant::from(gio::glib::variant::ObjectPath::try_from(p.to_owned()).unwrap()),
            ])
        };
        assert_eq!(
            obj_of(&v(":1.5", "/org/a11y/atspi/accessible/7")),
            Some((":1.5".into(), "/org/a11y/atspi/accessible/7".into()))
        );
        assert_eq!(obj_of(&v(":1.5", NULL_PATH)), None);
        assert_eq!(obj_of(&v("", "/a")), None);
    }
}
