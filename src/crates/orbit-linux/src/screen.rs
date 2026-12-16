//! Pointer and monitors on X11; on Wayland the pointer comes from the shield (wayland.rs). Coordinates are X root pixels, which are physical pixels, as on Windows.
use crate::x11::x;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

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

const FALLBACK: Area = Area {
    x: 0.0,
    y: 0.0,
    w: 1920.0,
    h: 1080.0,
};

pub fn cursor() -> (f64, f64) {
    // Over a Wayland app X11 still reports where the pointer last was over an X11 window.
    if let Some(p) = crate::wayland::active()
        .then(crate::wayland::pointer)
        .flatten()
    {
        return p;
    }
    x().and_then(|x| {
        let r = x.conn.query_pointer(x.root).ok()?.reply().ok()?;
        Some((r.root_x as f64, r.root_y as f64))
    })
    .unwrap_or_else(|| {
        let (a, _) = primary();
        (a.x + a.w / 2.0, a.y + a.h / 2.0)
    })
}

/// The monitors as (bounds, primary), physical pixels.
pub(crate) fn monitor_bounds() -> Vec<(Area, bool)> {
    monitors()
}

/// The monitors as (bounds, primary). RandR 1.5 monitors; the whole root window when RandR is missing.
fn monitors() -> Vec<(Area, bool)> {
    let Some(x) = x() else {
        return vec![(FALLBACK, true)];
    };
    let listed = x
        .conn
        .randr_get_monitors(x.root, true)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| {
            r.monitors
                .iter()
                .map(|m| {
                    let a = Area {
                        x: m.x as f64,
                        y: m.y as f64,
                        w: m.width as f64,
                        h: m.height as f64,
                    };
                    (a, m.primary)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !listed.is_empty() {
        return listed;
    }
    let s = &x11rb::connection::Connection::setup(&x.conn).roots[0];
    vec![(
        Area {
            x: 0.0,
            y: 0.0,
            w: s.width_in_pixels as f64,
            h: s.height_in_pixels as f64,
        },
        true,
    )]
}

/// The desktop's work area (`_NET_WORKAREA`, set by the window manager: screen minus panels and docks).
fn workarea() -> Option<Area> {
    let x = x()?;
    let desktop = x
        .root_cardinals("_NET_CURRENT_DESKTOP")
        .and_then(|v| v.first().copied())
        .unwrap_or(0) as usize;
    let v = x.root_cardinals("_NET_WORKAREA")?;
    let r = v
        .get(desktop * 4..desktop * 4 + 4)
        .or_else(|| v.get(0..4))?;
    Some(Area {
        x: r[0] as f64,
        y: r[1] as f64,
        w: r[2] as f64,
        h: r[3] as f64,
    })
}

pub fn monitor_at(px: f64, py: f64) -> Monitor {
    let mons = monitors();
    let bounds = pick(&mons, px, py);
    let work = workarea()
        .and_then(|w| intersect(bounds, w))
        .unwrap_or(bounds);
    Monitor {
        work,
        scale: dpi_scale() * text_scale(),
    }
}

/// The monitor containing the point, else the nearest one (Windows: MONITOR_DEFAULTTONEAREST).
fn pick(mons: &[(Area, bool)], px: f64, py: f64) -> Area {
    let dist = |a: &Area| {
        let dx = (a.x - px).max(px - (a.x + a.w - 1.0)).max(0.0);
        let dy = (a.y - py).max(py - (a.y + a.h - 1.0)).max(0.0);
        dx * dx + dy * dy
    };
    mons.iter()
        .map(|(a, _)| *a)
        .min_by(|a, b| dist(a).total_cmp(&dist(b)))
        .unwrap_or(FALLBACK)
}

fn intersect(a: Area, b: Area) -> Option<Area> {
    let (x0, y0) = (a.x.max(b.x), a.y.max(b.y));
    let (x1, y1) = ((a.x + a.w).min(b.x + b.w), (a.y + a.h).min(b.y + b.h));
    (x1 > x0 && y1 > y0).then_some(Area {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

/// Display scale from `Xft.dpi` in the X resources (GNOME and KDE set it: 96 is 100%, 192 is 200%).
fn dpi_scale() -> f64 {
    let dpi = x().and_then(|x| {
        let r = x
            .conn
            .get_property(
                false,
                x.root,
                AtomEnum::RESOURCE_MANAGER,
                AtomEnum::STRING,
                0,
                1 << 16,
            )
            .ok()?
            .reply()
            .ok()?;
        xft_dpi(&String::from_utf8_lossy(&r.value))
    });
    dpi.map(|d| d / 96.0).unwrap_or(1.0)
}

fn xft_dpi(resources: &str) -> Option<f64> {
    resources.lines().find_map(|l| {
        let v = l.strip_prefix("Xft.dpi:")?.trim().parse::<f64>().ok()?;
        (48.0..=480.0).contains(&v).then_some(v)
    })
}

/// Windows grows CSS pixels with its Text size setting. WebKitGTK does not scale CSS pixels with the desktop's text size,
/// so windows need no extra room here; #39 checks large text live.
pub fn text_scale() -> f64 {
    1.0
}

/// The primary monitor's full bounds (panels included) and scale factor.
pub fn primary() -> (Area, f64) {
    let mons = monitors();
    let a = mons
        .iter()
        .find(|(_, p)| *p)
        .or(mons.first())
        .map(|(a, _)| *a)
        .unwrap_or(FALLBACK);
    (a, dpi_scale())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(x: f64, y: f64, w: f64, h: f64) -> Area {
        Area { x, y, w, h }
    }

    #[test]
    fn the_monitor_under_the_point_else_the_nearest() {
        let mons = [
            (a(0.0, 0.0, 1920.0, 1080.0), true),
            (a(1920.0, 0.0, 2560.0, 1440.0), false),
        ];
        assert_eq!(pick(&mons, 100.0, 100.0), mons[0].0);
        assert_eq!(pick(&mons, 2000.0, 1300.0), mons[1].0);
        assert_eq!(pick(&mons, 5000.0, 10.0), mons[1].0);
        assert_eq!(pick(&[], 0.0, 0.0), FALLBACK);
    }

    #[test]
    fn work_area_is_the_monitor_minus_panels() {
        // GNOME: one top bar 32 px high over a two-monitor desktop.
        let work = a(0.0, 32.0, 4480.0, 1408.0);
        assert_eq!(
            intersect(a(0.0, 0.0, 1920.0, 1080.0), work),
            Some(a(0.0, 32.0, 1920.0, 1048.0))
        );
        assert_eq!(
            intersect(a(0.0, 0.0, 10.0, 10.0), a(20.0, 20.0, 5.0, 5.0)),
            None
        );
    }

    #[test]
    fn xft_dpi_is_read() {
        assert_eq!(xft_dpi("Xft.antialias:\t1\nXft.dpi:\t192\n"), Some(192.0));
        assert_eq!(xft_dpi("Xft.dpi: 96"), Some(96.0));
        assert_eq!(xft_dpi("Xft.dpi: nonsense"), None);
        assert_eq!(xft_dpi(""), None);
    }
}
