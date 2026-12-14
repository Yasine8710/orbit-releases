#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi.max(lo))
}

/// JS `Math.round`: halves go up.
fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// Window origin for a popup whose visible card is `card_w` x `card_h` and sits `margin` px inside the window.
/// The card goes `offset` px right/below the pointer; near the work-area edge it flips to the other side
/// so it never covers the pointer, and is finally clamped inside the area.
pub fn place_popup(
    cursor: Pt,
    area: Rect,
    card_w: f64,
    card_h: f64,
    margin: f64,
    offset: f64,
) -> Pt {
    let mut cx = cursor.x + offset;
    if cx + card_w > area.x + area.width {
        cx = cursor.x - offset - card_w;
    }
    let mut cy = cursor.y + offset;
    if cy + card_h > area.y + area.height {
        cy = cursor.y - offset - card_h;
    }
    cx = clamp(cx, area.x, area.x + area.width - card_w);
    cy = clamp(cy, area.y, area.y + area.height - card_h);
    Pt {
        x: round(cx - margin),
        y: round(cy - margin),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 800.0,
    };

    #[test]
    fn goes_right_and_below_the_pointer() {
        let p = place_popup(Pt { x: 100.0, y: 100.0 }, AREA, 300.0, 200.0, 10.0, 18.0);
        assert_eq!(p, Pt { x: 108.0, y: 108.0 });
    }

    #[test]
    fn flips_left_and_up_near_the_edges() {
        let p = place_popup(Pt { x: 900.0, y: 700.0 }, AREA, 300.0, 200.0, 10.0, 18.0);
        assert_eq!(
            p,
            Pt {
                x: 900.0 - 18.0 - 300.0 - 10.0,
                y: 700.0 - 18.0 - 200.0 - 10.0
            }
        );
    }

    #[test]
    fn a_card_larger_than_the_area_is_pinned_to_its_origin() {
        let p = place_popup(Pt { x: 5.0, y: 5.0 }, AREA, 2000.0, 2000.0, 0.0, 18.0);
        assert_eq!(p, Pt { x: 0.0, y: 0.0 });
    }
}
