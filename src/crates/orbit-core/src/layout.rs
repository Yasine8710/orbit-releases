//! Menu window sizes, in DIP. Ported from `menu-layout.ts`.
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

/// Window size for a menu style; the Stack grows with the number of actions.
pub fn menu_size(style: MenuStyle, count: usize) -> (f64, f64) {
    match style {
        MenuStyle::List => (LIST_W, LIST_PAD * 2.0 + count as f64 * LIST_ROW + LIST_HINT),
        MenuStyle::Ring => (RING, RING + HINT_H),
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
    }
}
