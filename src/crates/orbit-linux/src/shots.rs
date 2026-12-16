//! Screen capture: one picture per monitor, taken before any overlay shows. On X11 straight from the X server; on Wayland,
//! where X11 sees only its own windows, one picture of the whole desktop from the Screenshot portal, cut per monitor.
use crate::screen;
use crate::x11::x;
pub use orbit_core::shot::Shot;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};

/// One picture per monitor, physical pixels.
pub fn capture_all() -> Vec<Shot> {
    let desktop = desktop();
    screen::monitor_bounds()
        .into_iter()
        .filter_map(|(a, _)| match &desktop {
            Some(d) => cut(d, a),
            None => grab(a.x as i32, a.y as i32, a.w as u32, a.h as u32),
        })
        .collect()
}

/// The primary monitor, whole.
pub fn capture_primary() -> Option<Shot> {
    let (a, _) = screen::primary();
    match desktop() {
        Some(d) => cut(&d, a),
        None => grab(a.x as i32, a.y as i32, a.w as u32, a.h as u32),
    }
}

/// The whole desktop from the portal, on Wayland only.
fn desktop() -> Option<Shot> {
    if !crate::wayland::active() {
        return None;
    }
    let (width, height, rgba) = crate::portal::screenshot()?;
    Some(Shot {
        x: 0,
        y: 0,
        width,
        height,
        scale: 1.0,
        rgba,
    })
}

fn cut(d: &Shot, a: screen::Area) -> Option<Shot> {
    let mut s = d.crop(a.x as u32, a.y as u32, a.w as u32, a.h as u32)?;
    s.scale = screen::monitor_at(a.x + 1.0, a.y + 1.0).scale;
    Some(s)
}

fn grab(x0: i32, y0: i32, w: u32, h: u32) -> Option<Shot> {
    let x = x()?;
    if w == 0 || h == 0 {
        return None;
    }
    let r = x
        .conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            x.root,
            x0 as i16,
            y0 as i16,
            w as u16,
            h as u16,
            !0,
        )
        .ok()?
        .reply()
        .ok()?;
    let rgba = to_rgba(&r.data, w, h, r.depth)?;
    Some(Shot {
        x: x0,
        y: y0,
        width: w,
        height: h,
        scale: screen::monitor_at(x0 as f64 + 1.0, y0 as f64 + 1.0).scale,
        rgba,
    })
}

/// X ZPixmap at depth 24/32 is BGRX, 4 bytes a pixel, rows not padded beyond that: to opaque RGBA.
fn to_rgba(data: &[u8], w: u32, h: u32, depth: u8) -> Option<Vec<u8>> {
    let n = (w * h) as usize;
    if !(depth == 24 || depth == 32) || data.len() < n * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(n * 4);
    for px in data[..n * 4].as_chunks::<4>().0 {
        out.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgrx_becomes_opaque_rgba() {
        assert_eq!(
            to_rgba(&[1, 2, 3, 0, 10, 20, 30, 0], 2, 1, 24),
            Some(vec![3, 2, 1, 255, 30, 20, 10, 255])
        );
        assert_eq!(to_rgba(&[1, 2, 3], 1, 1, 24), None);
        assert_eq!(to_rgba(&[0; 4], 1, 1, 16), None);
    }

    #[test]
    fn the_real_screen_can_be_captured() {
        if std::env::var_os("DISPLAY").is_none() {
            return;
        }
        if let Some(s) = capture_all().first() {
            assert_eq!(s.rgba.len(), (s.width * s.height * 4) as usize);
        }
    }
}
