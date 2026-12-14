//! Pure helpers for the screen-region picker: drag maths and DPI mapping. Ported from `region-core.ts`.
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A drag smaller than this (in CSS px) counts as a stray click.
pub const MIN_SIDE: f64 = 6.0;

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}

/// Two drag corners (in any order) become a rectangle inside the view. None when it is too small to be a choice.
pub fn drag_rect(a: Pt, b: Pt, view: Size) -> Option<Rect> {
    let x0 = clamp(a.x.min(b.x), 0.0, view.width);
    let x1 = clamp(a.x.max(b.x), 0.0, view.width);
    let y0 = clamp(a.y.min(b.y), 0.0, view.height);
    let y1 = clamp(a.y.max(b.y), 0.0, view.height);
    if x1 - x0 < MIN_SIDE || y1 - y0 < MIN_SIDE {
        None
    } else {
        Some(Rect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        })
    }
}

/// JS `Math.round`: halves go up.
fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// Maps a rectangle in the overlay's CSS pixels onto the captured image of that display. The two sizes differ by the
/// display scale or by rounding, so the ratio is taken from the sizes themselves. Edges are rounded, not x and width,
/// so neighbouring regions never gain or lose a pixel. None when nothing is left.
pub fn to_image_rect(r: Rect, view: Size, img: Size) -> Option<Rect> {
    if !(view.width > 0.0 && view.height > 0.0 && img.width > 0.0 && img.height > 0.0) {
        return None;
    }
    let (sx, sy) = (img.width / view.width, img.height / view.height);
    let x0 = clamp(round(r.x * sx), 0.0, img.width);
    let x1 = clamp(round((r.x + r.width) * sx), 0.0, img.width);
    let y0 = clamp(round(r.y * sy), 0.0, img.height);
    let y1 = clamp(round((r.y + r.height) * sy), 0.0, img.height);
    (x1 > x0 && y1 > y0).then_some(Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    pub a: Pt,
    pub b: Pt,
    pub view: Size,
}

/// The overlay page's message, checked: it comes from a renderer, so every field must be a finite number.
pub fn parse_drag(raw: &Value) -> Option<Drag> {
    let n = |k: &str| raw.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
    let (x0, y0, x1, y1, vw, vh) = (n("x0")?, n("y0")?, n("x1")?, n("y1")?, n("vw")?, n("vh")?);
    (vw > 0.0 && vh > 0.0).then_some(Drag {
        a: Pt { x: x0, y: y0 },
        b: Pt { x: x1, y: y1 },
        view: Size {
            width: vw,
            height: vh,
        },
    })
}

/// File name of a saved screenshot, from the local time: Orbit-20261030-153012.png
pub fn screenshot_name(y: u16, mo: u16, d: u16, h: u16, mi: u16, s: u16) -> String {
    format!("Orbit-{y}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.png")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const VIEW: Size = Size {
        width: 1000.0,
        height: 800.0,
    };

    #[test]
    fn corners_in_any_order_and_clamped() {
        let r = drag_rect(Pt { x: 300.0, y: 200.0 }, Pt { x: 100.0, y: 50.0 }, VIEW).unwrap();
        assert_eq!(
            r,
            Rect {
                x: 100.0,
                y: 50.0,
                width: 200.0,
                height: 150.0
            }
        );
        let c = drag_rect(
            Pt { x: -50.0, y: -50.0 },
            Pt {
                x: 2000.0,
                y: 900.0,
            },
            VIEW,
        )
        .unwrap();
        assert_eq!(
            c,
            Rect {
                x: 0.0,
                y: 0.0,
                width: 1000.0,
                height: 800.0
            }
        );
    }

    #[test]
    fn a_tiny_drag_is_a_stray_click() {
        assert!(drag_rect(Pt { x: 10.0, y: 10.0 }, Pt { x: 15.0, y: 100.0 }, VIEW).is_none());
        assert!(drag_rect(Pt { x: 10.0, y: 10.0 }, Pt { x: 16.0, y: 16.0 }, VIEW).is_some());
    }

    #[test]
    fn maps_css_pixels_to_image_pixels_with_scale() {
        let img = Size {
            width: 1500.0,
            height: 1200.0,
        }; // 150% display
        let r = to_image_rect(
            Rect {
                x: 100.0,
                y: 100.0,
                width: 200.0,
                height: 100.0,
            },
            VIEW,
            img,
        )
        .unwrap();
        assert_eq!(
            r,
            Rect {
                x: 150.0,
                y: 150.0,
                width: 300.0,
                height: 150.0
            }
        );
    }

    #[test]
    fn edges_are_rounded_so_neighbours_stay_exact() {
        let img = Size {
            width: 1250.0,
            height: 1000.0,
        }; // 125%
        let left = to_image_rect(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 101.0,
                height: 10.0,
            },
            VIEW,
            img,
        )
        .unwrap();
        let right = to_image_rect(
            Rect {
                x: 101.0,
                y: 0.0,
                width: 99.0,
                height: 10.0,
            },
            VIEW,
            img,
        )
        .unwrap();
        assert_eq!(left.x + left.width, right.x);
    }

    #[test]
    fn degenerate_sizes_give_nothing() {
        let r = Rect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        };
        assert!(to_image_rect(
            r,
            Size {
                width: 0.0,
                height: 800.0
            },
            VIEW
        )
        .is_none());
        assert!(to_image_rect(
            r,
            VIEW,
            Size {
                width: 0.0,
                height: 1.0
            }
        )
        .is_none());
    }

    #[test]
    fn drag_messages_must_be_finite_numbers() {
        let ok = json!({"x0":1,"y0":2,"x1":3,"y1":4,"vw":100,"vh":50});
        assert!(parse_drag(&ok).is_some());
        assert!(parse_drag(&json!({"x0":"1","y0":2,"x1":3,"y1":4,"vw":100,"vh":50})).is_none());
        assert!(parse_drag(&json!({"x0":1,"y0":2,"x1":3,"y1":4,"vw":0,"vh":50})).is_none());
        assert!(parse_drag(&json!({"x0":1})).is_none());
        assert!(parse_drag(&json!(null)).is_none());
    }

    #[test]
    fn screenshot_names_are_padded() {
        assert_eq!(
            screenshot_name(2026, 10, 30, 15, 30, 12),
            "Orbit-20261030-153012.png"
        );
        assert_eq!(
            screenshot_name(2026, 1, 2, 3, 4, 5),
            "Orbit-20260102-030405.png"
        );
    }
}
