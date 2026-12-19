//! Menu window sizes, in DIP. Ported from `menu-layout.ts`.
use crate::place::Rect;
use crate::settings::MenuStyle;

/// The ring is centred on the pointer inside this square.
pub const RING: f64 = 320.0;
const HINT_H: f64 = 44.0;
const LIST_W: f64 = 248.0;
pub const LIST_ROW: f64 = 38.0;
pub const LIST_PAD: f64 = 8.0;
pub const LIST_HINT: f64 = 38.0;
/// Gap between the pointer and the Stack card.
pub const LIST_OFFSET: f64 = 18.0;
/// Floating selection badge window (split pill: mark | action label, room for "Zusammenfassen" and the shadow) and its
/// offset from the pointer, in DIP.
pub const BADGE_W: f64 = 188.0;
pub const BADGE_H: f64 = 48.0;
pub const BADGE_OFFSET: f64 = 12.0;

/// The Arc is drawn inside this square, around the pointer; it opens downward when the room above is less than
/// `ARC_ROOM_UP`.
pub const ARC: f64 = 400.0;
pub const ARC_ROOM_UP: f64 = 200.0;
/// The Dock: room above the row for the magnified button, the row, and the name below it.
pub const DOCK_H: f64 = 136.0;
const DOCK_SLOT: f64 = 42.0;
const DOCK_PAD: f64 = 96.0;
/// Gap between the pointer and the Dock window.
pub const DOCK_OFFSET: f64 = 6.0;

/// Where an Arc or Dock window goes (physical pixels), and the pointer's place inside it in DIP, which the page draws
/// around. `down`: the Arc opens downward (too close to the top of the screen).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuPlace {
    pub x: f64,
    pub y: f64,
    pub origin: (f64, f64),
    pub down: bool,
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi.max(lo))
}

/// Arc: centred on the pointer and kept on screen, like the ring.
pub fn place_arc(cx: f64, cy: f64, work: Rect, scale: f64) -> MenuPlace {
    let side = ARC * scale;
    let x = clamp(cx - side / 2.0, work.x, work.x + work.width - side).round();
    let y = clamp(cy - side / 2.0, work.y, work.y + work.height - side).round();
    MenuPlace {
        x,
        y,
        origin: ((cx - x) / scale, (cy - y) / scale),
        down: (cy - work.y) / scale < ARC_ROOM_UP,
    }
}

/// Dock: centred under the pointer, or above it when there is no room below.
pub fn place_dock(cx: f64, cy: f64, work: Rect, scale: f64, count: usize) -> MenuPlace {
    let (w, h) = menu_size(MenuStyle::Dock, count);
    let (pw, ph) = (w * scale, h * scale);
    let gap = DOCK_OFFSET * scale;
    let below = cy + gap + ph <= work.y + work.height;
    let x = clamp(cx - pw / 2.0, work.x, work.x + work.width - pw).round();
    let y = clamp(
        if below { cy + gap } else { cy - gap - ph },
        work.y,
        work.y + work.height - ph,
    )
    .round();
    MenuPlace {
        x,
        y,
        origin: ((cx - x) / scale, (cy - y) / scale),
        down: below,
    }
}

/// Window size for a menu style; the Stack and the Dock grow with the number of actions.
pub fn menu_size(style: MenuStyle, count: usize) -> (f64, f64) {
    match style {
        MenuStyle::List => (LIST_W, LIST_PAD * 2.0 + count as f64 * LIST_ROW + LIST_HINT),
        MenuStyle::Ring => (RING, RING + HINT_H),
        MenuStyle::Arc => (ARC, ARC),
        MenuStyle::Dock => (count as f64 * DOCK_SLOT + DOCK_PAD, DOCK_H),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_is_fixed_and_stack_grows() {
        assert_eq!(menu_size(MenuStyle::Ring, 10), (320.0, 364.0));
        assert_eq!(menu_size(MenuStyle::List, 10), (248.0, 16.0 + 380.0 + 38.0));
        assert!(menu_size(MenuStyle::List, 11).1 > menu_size(MenuStyle::List, 10).1);
        assert_eq!(menu_size(MenuStyle::Arc, 14), (400.0, 400.0));
        assert!(menu_size(MenuStyle::Dock, 14).0 > menu_size(MenuStyle::Dock, 8).0);
    }

    const WORK: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1040.0,
    };

    #[test]
    fn arc_centres_on_the_pointer_and_flips_near_the_top() {
        let p = place_arc(960.0, 600.0, WORK, 1.0);
        assert_eq!(
            (p.x, p.y, p.origin, p.down),
            (760.0, 400.0, (200.0, 200.0), false)
        );
        let top = place_arc(960.0, 80.0, WORK, 1.0);
        assert!(top.down);
        assert_eq!(top.y, 0.0);
        assert_eq!(top.origin, (200.0, 80.0));
        // At 150 % the window is 600 px, the origin stays in DIP.
        let hi = place_arc(960.0, 600.0, WORK, 1.5);
        assert_eq!(hi.origin, (200.0, 200.0));
    }

    #[test]
    fn dock_sits_under_the_pointer_or_above_it_at_the_bottom() {
        let p = place_dock(960.0, 300.0, WORK, 1.0, 8);
        assert!(p.down);
        assert_eq!(p.y, 306.0);
        assert_eq!(p.origin.0, menu_size(MenuStyle::Dock, 8).0 / 2.0);
        let low = place_dock(960.0, 1000.0, WORK, 1.0, 8);
        assert!(!low.down);
        assert_eq!(low.y, 1000.0 - 6.0 - DOCK_H);
        let left = place_dock(10.0, 300.0, WORK, 1.0, 8);
        assert_eq!(left.x, 0.0);
    }
}
