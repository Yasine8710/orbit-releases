//! Accessibility reads (Windows: UI Automation), over AT-SPI on the accessibility bus. Unknown counts as a password field, as on Windows.
use gio::glib::{Variant, VariantTy};
use gio::prelude::*;
use std::sync::OnceLock;
use std::time::Duration;

const ROLE_PASSWORD_TEXT: u32 = 40;
const STATE_ACTIVE: u32 = 1;
const STATE_FOCUSED: u32 = 12;
const STATE_SHOWING: u32 = 25;
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const COMPONENT: &str = "org.a11y.atspi.Component";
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

fn is_password(o: &Obj) -> Option<bool> {
    Some(
        call(o, ACCESSIBLE, "GetRole", None, "(u)")?
            .child_value(0)
            .get::<u32>()?
            == ROLE_PASSWORD_TEXT,
    )
}

/// Every app window on screen, the active one first.
fn windows() -> Vec<Obj> {
    let root = (
        "org.a11y.atspi.Registry".to_owned(),
        "/org/a11y/atspi/accessible/root".to_owned(),
    );
    let mut wins: Vec<(Obj, u64)> = children(&root)
        .iter()
        .flat_map(children)
        .map(|w| {
            let s = states(&w);
            (w, s)
        })
        .filter(|(_, s)| has(*s, STATE_SHOWING))
        .collect();
    wins.sort_by_key(|(_, s)| !has(*s, STATE_ACTIVE));
    wins.into_iter().map(|(w, _)| w).collect()
}

fn deepest_at(win: &Obj, x: i32, y: i32) -> Option<Obj> {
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
    let mut cur = win.clone();
    for _ in 0..64 {
        match call(
            &cur,
            COMPONENT,
            "GetAccessibleAtPoint",
            Some((x, y, SCREEN).to_variant()),
            "((so))",
        )
        .and_then(|v| obj_of(&v.child_value(0)))
        {
            Some(next) if next != cur => cur = next,
            _ => break,
        }
    }
    Some(cur)
}

/// The focused object inside a window, through the Collection interface (one call, no tree walk).
fn focused_in(win: &Obj) -> Option<Obj> {
    let set = 1u64 << STATE_FOCUSED;
    let rule = Variant::tuple_from_iter([
        vec![set as i32, (set >> 32) as i32].to_variant(),
        1i32.to_variant(), // match all listed states
        std::collections::HashMap::<String, String>::new().to_variant(),
        0i32.to_variant(),
        Vec::<i32>::new().to_variant(),
        0i32.to_variant(),
        Vec::<String>::new().to_variant(),
        0i32.to_variant(),
        false.to_variant(),
    ]);
    let args = Variant::tuple_from_iter([
        rule,
        0u32.to_variant(),
        1i32.to_variant(),
        true.to_variant(),
    ]);
    let v = call(
        win,
        "org.a11y.atspi.Collection",
        "GetMatches",
        Some(args),
        "(a(so))",
    )?;
    v.child_value(0).iter().find_map(|c| obj_of(&c))
}

impl Uia {
    pub fn new() -> Uia {
        Uia
    }

    /// Selections come from PRIMARY on X11; AT-SPI selection reads arrive with Wayland (#36).
    pub fn read(&self, _timeout: Duration) -> String {
        String::new()
    }

    /// Whether the element at a screen point is a password box (true also when unknown).
    pub fn password_at(&self, x: i32, y: i32) -> bool {
        windows()
            .iter()
            .find_map(|w| deepest_at(w, x, y))
            .and_then(|o| is_password(&o))
            .unwrap_or(true)
    }

    /// Whether the element with keyboard focus is a password box (true also when unknown).
    pub fn password_focused(&self) -> bool {
        windows()
            .iter()
            .take(1)
            .find_map(focused_in)
            .and_then(|o| is_password(&o))
            .unwrap_or(true)
    }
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
