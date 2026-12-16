//! GNOME's own remote input (org.gnome.Mutter.RemoteDesktop) for computer control on Wayland, where XTest reaches only
//! XWayland apps. Mutter takes absolute pointer points per screen-cast stream, so the session records each monitor; nothing
//! reads those streams. No permission question; GNOME shows its "being controlled" sign while a session is open.
use crate::theme::session_bus;
use gio::glib::{prelude::*, Variant, VariantDict};
use std::sync::Mutex;

const RD: &str = "org.gnome.Mutter.RemoteDesktop";
const SC: &str = "org.gnome.Mutter.ScreenCast";
const BTN_LEFT: i32 = 0x110; // evdev codes
const BTN_RIGHT: i32 = 0x111;

/// Where the last move put the pointer: Wayland tells clients nothing about it.
static LAST: Mutex<Option<(f64, f64)>> = Mutex::new(None);

/// A logical monitor in desktop pixels, its connector, and stream pixels per desktop pixel.
#[derive(Debug, Clone, PartialEq)]
struct Mon {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    k: f64,
    connector: String,
}

/// The monitor holding the point and the point in that monitor's stream.
fn place(mons: &[Mon], px: f64, py: f64) -> Option<(usize, f64, f64)> {
    let i = mons
        .iter()
        .position(|m| px >= m.x && py >= m.y && px < m.x + m.w && py < m.y + m.h)?;
    let m = &mons[i];
    Some((i, (px - m.x) * m.k, (py - m.y) * m.k))
}

fn call(
    bus: &gio::DBusConnection,
    name: &str,
    path: &str,
    iface: &str,
    method: &str,
    args: Option<Variant>,
) -> Option<Variant> {
    bus.call_sync(
        Some(name),
        path,
        iface,
        method,
        args.as_ref(),
        None,
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
    )
    .ok()
}

/// The monitors from DisplayConfig.GetCurrentState. In the logical layout a stream is in device pixels (desktop x scale).
fn monitors(bus: &gio::DBusConnection) -> Vec<Mon> {
    const DC: &str = "org.gnome.Mutter.DisplayConfig";
    let Some(st) = call(
        bus,
        DC,
        "/org/gnome/Mutter/DisplayConfig",
        DC,
        "GetCurrentState",
        None,
    ) else {
        return vec![];
    };
    // Each monitor's current mode size, by connector.
    let mut sizes = vec![];
    for m in st.child_value(1).iter() {
        let connector = m
            .child_value(0)
            .child_value(0)
            .str()
            .unwrap_or("")
            .to_owned();
        for mode in m.child_value(1).iter() {
            let props = VariantDict::new(Some(&mode.child_value(6)));
            if props.lookup::<bool>("is-current").ok().flatten() == Some(true) {
                let (w, h) = (
                    mode.child_value(1).get::<i32>(),
                    mode.child_value(2).get::<i32>(),
                );
                sizes.push((
                    connector.clone(),
                    w.unwrap_or(0) as f64,
                    h.unwrap_or(0) as f64,
                ));
            }
        }
    }
    let logical_layout = VariantDict::new(Some(&st.child_value(3)))
        .lookup::<u32>("layout-mode")
        .ok()
        .flatten()
        != Some(2); // 2 = physical
    st.child_value(2)
        .iter()
        .filter_map(|l| {
            let connector = l
                .child_value(5)
                .iter()
                .next()?
                .child_value(0)
                .str()?
                .to_owned();
            let (_, w, h) = sizes.iter().find(|s| s.0 == connector)?;
            let scale = l.child_value(2).get::<f64>()?;
            let k = if logical_layout { scale } else { 1.0 };
            Some(Mon {
                x: l.child_value(0).get::<i32>()? as f64,
                y: l.child_value(1).get::<i32>()? as f64,
                w: w / k,
                h: h / k,
                k,
                connector,
            })
        })
        .collect()
}

/// One remote-input session; it closes when dropped. Open one per agent action.
pub struct Session {
    bus: gio::DBusConnection,
    path: String,
    mons: Vec<Mon>,
    streams: Vec<String>,
}

impl Session {
    /// None where GNOME's remote input does not exist (KDE and others) or refuses.
    pub fn open() -> Option<Session> {
        let bus = session_bus()?.clone();
        let path = call(
            &bus,
            RD,
            "/org/gnome/Mutter/RemoteDesktop",
            RD,
            "CreateSession",
            None,
        )?
        .child_value(0)
        .str()?
        .to_owned();
        let mut s = Session {
            bus,
            path,
            mons: vec![],
            streams: vec![],
        };
        let get = ("org.gnome.Mutter.RemoteDesktop.Session", "SessionId").to_variant();
        let id = call(
            &s.bus,
            RD,
            &s.path,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(get),
        )?
        .child_value(0)
        .as_variant()?
        .str()?
        .to_owned();
        let o = VariantDict::new(None);
        o.insert("remote-desktop-session-id", id);
        let cast = call(
            &s.bus,
            SC,
            "/org/gnome/Mutter/ScreenCast",
            SC,
            "CreateSession",
            Some(Variant::tuple_from_iter([o.end()])),
        )?
        .child_value(0)
        .str()?
        .to_owned();
        s.mons = monitors(&s.bus);
        if s.mons.is_empty() {
            return None; // no point could be reached: XTest then
        }
        for m in &s.mons {
            let args =
                Variant::tuple_from_iter([m.connector.to_variant(), VariantDict::new(None).end()]);
            let stream = call(
                &s.bus,
                SC,
                &cast,
                "org.gnome.Mutter.ScreenCast.Session",
                "RecordMonitor",
                Some(args),
            )?;
            s.streams.push(stream.child_value(0).str()?.to_owned());
        }
        s.notify("Start", None)?;
        Some(s)
    }

    fn notify(&self, method: &str, args: Option<Variant>) -> Option<Variant> {
        call(
            &self.bus,
            RD,
            &self.path,
            "org.gnome.Mutter.RemoteDesktop.Session",
            method,
            args,
        )
    }

    /// Moves the pointer to a desktop point (the coordinates XTest uses). False when the point is on no monitor.
    pub fn move_to(&self, px: f64, py: f64) -> bool {
        let Some((i, x, y)) = place(&self.mons, px, py) else {
            return false;
        };
        let sent = self
            .notify(
                "NotifyPointerMotionAbsolute",
                Some((self.streams[i].as_str(), x, y).to_variant()),
            )
            .is_some();
        if sent {
            *LAST.lock().unwrap_or_else(|p| p.into_inner()) = Some((px, py));
        }
        sent
    }

    pub fn button(&self, right: bool, down: bool) {
        let b = if right { BTN_RIGHT } else { BTN_LEFT };
        self.notify("NotifyPointerButton", Some((b, down).to_variant()));
    }

    /// Positive `n` scrolls down, as on Windows.
    pub fn scroll(&self, n: i32) {
        self.notify("NotifyPointerAxisDiscrete", Some((0u32, n).to_variant()));
    }

    pub fn key(&self, keysym: u32, down: bool) {
        self.notify("NotifyKeyboardKeysym", Some((keysym, down).to_variant()));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.notify("Stop", None);
    }
}

/// Where the last remote move left the pointer.
pub fn last() -> Option<(f64, f64)> {
    *LAST.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(x: f64, w: f64, k: f64) -> Mon {
        Mon {
            x,
            y: 0.0,
            w,
            h: 1080.0,
            k,
            connector: String::new(),
        }
    }

    #[test]
    fn a_point_lands_in_its_monitors_stream() {
        let mons = [mon(0.0, 1920.0, 1.0), mon(1920.0, 1280.0, 2.0)];
        assert_eq!(place(&mons, 100.0, 50.0), Some((0, 100.0, 50.0)));
        assert_eq!(
            place(&mons, 2020.0, 50.0),
            Some((1, 200.0, 100.0)),
            "device pixels on a 200% monitor"
        );
        assert_eq!(place(&mons, 1919.0, 1079.0), Some((0, 1919.0, 1079.0)));
        assert_eq!(place(&mons, 3200.0, 0.0), None, "right of the last monitor");
        assert_eq!(place(&mons, -1.0, 0.0), None);
    }
}
