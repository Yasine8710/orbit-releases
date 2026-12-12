//! Orbit Bar on several screens: which screens get a bar, and which bar window goes where when screens come and go, change
//! resolution or scale, or the pointer moves to another one. Windows are reused rather than rebuilt (each one holds a web page).
use serde::{Deserialize, Serialize};

/// Where the bar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarScreens {
    /// The main (primary) screen only, as before.
    #[default]
    Main,
    /// One bar on every screen.
    All,
    /// One bar, on the screen the pointer is on.
    Pointer,
}

/// One monitor: full bounds in physical pixels, its scale (1.0 at 96 dpi) and whether it is the primary one.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Mon {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f64,
    pub primary: bool,
}

impl Mon {
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x as f64
            && px < (self.x + self.w) as f64
            && py >= self.y as f64
            && py < (self.y + self.h) as f64
    }

    /// Same place and size (the scale may differ).
    pub fn same_place(&self, o: &Mon) -> bool {
        (self.x, self.y, self.w, self.h) == (o.x, o.y, o.w, o.h)
    }
}

/// The screens that get a bar. `Main`: the primary one (the first listed when none says it is primary). `All`: every one.
/// `Pointer`: the one under the pointer, except that `keep` (the screen of a bar that is open or driven from the keyboard) stays
/// while it is still there, so an open bar never jumps away, and that in Always mode it is the main screen: a bar that reserves a
/// strip would push windows about each time the pointer crossed screens. No monitors: no targets.
pub fn targets(
    mons: &[Mon],
    screens: BarScreens,
    always: bool,
    pointer: (f64, f64),
    keep: Option<Mon>,
) -> Vec<Mon> {
    let main = mons.iter().find(|m| m.primary).or(mons.first()).copied();
    let one = match screens {
        BarScreens::All => return mons.to_vec(),
        BarScreens::Pointer if !always => keep
            .and_then(|k| mons.iter().find(|m| m.same_place(&k)))
            .or_else(|| mons.iter().find(|m| m.contains(pointer.0, pointer.1)))
            .copied()
            .or(main),
        _ => main,
    };
    one.into_iter().collect()
}

/// Which existing bar each target screen gets. `current` are the screens the bars are on now. A bar stays on a screen that is still
/// in the same place; the other bars move, in order, to the screens left over (a resolution change, a new primary screen, the pointer
/// on another screen); bars still left over are closed and screens still left over get a new bar. Returns the index of the bar to
/// reuse for each target (None: make one) and the indexes of the bars to close.
pub fn assign(current: &[Mon], targets: &[Mon]) -> (Vec<Option<usize>>, Vec<usize>) {
    let mut used = vec![false; current.len()];
    let mut out: Vec<Option<usize>> = targets
        .iter()
        .map(|t| {
            let i = (0..current.len()).find(|&i| !used[i] && current[i].same_place(t))?;
            used[i] = true;
            Some(i)
        })
        .collect();
    for slot in out.iter_mut().filter(|s| s.is_none()) {
        if let Some(i) = (0..current.len()).find(|&i| !used[i]) {
            used[i] = true;
            *slot = Some(i);
        }
    }
    let close = (0..current.len()).filter(|&i| !used[i]).collect();
    (out, close)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(x: i32, w: i32, primary: bool) -> Mon {
        Mon {
            x,
            y: 0,
            w,
            h: 1080,
            scale: 1.0,
            primary,
        }
    }

    #[test]
    fn main_is_the_primary_screen() {
        let a = mon(-1920, 1920, false);
        let b = mon(0, 2560, true);
        assert_eq!(
            targets(&[a, b], BarScreens::Main, false, (0.0, 0.0), None),
            vec![b]
        );
        // No screen says it is primary: the first one.
        let c = mon(0, 1920, false);
        assert_eq!(
            targets(&[c, a], BarScreens::Main, true, (0.0, 0.0), None),
            vec![c]
        );
        assert!(targets(&[], BarScreens::All, false, (0.0, 0.0), None).is_empty());
    }

    #[test]
    fn all_and_pointer() {
        let a = mon(0, 1920, true);
        let b = mon(1920, 1920, false);
        assert_eq!(
            targets(&[a, b], BarScreens::All, true, (0.0, 0.0), None),
            vec![a, b]
        );
        assert_eq!(
            targets(&[a, b], BarScreens::Pointer, false, (2000.0, 500.0), None),
            vec![b]
        );
        // A pointer outside every screen (a gap between them): the main one.
        assert_eq!(
            targets(&[a, b], BarScreens::Pointer, false, (5000.0, 0.0), None),
            vec![a]
        );
        // An open bar stays where it is while the pointer crosses over, unless its screen is gone.
        assert_eq!(
            targets(&[a, b], BarScreens::Pointer, false, (2000.0, 0.0), Some(a)),
            vec![a]
        );
        let gone = mon(5000, 800, false);
        assert_eq!(
            targets(
                &[a, b],
                BarScreens::Pointer,
                false,
                (2000.0, 0.0),
                Some(gone)
            ),
            vec![b]
        );
        // Always mode does not follow the pointer.
        assert_eq!(
            targets(&[a, b], BarScreens::Pointer, true, (2000.0, 0.0), None),
            vec![a]
        );
    }

    #[test]
    fn screen_added_and_removed() {
        let a = mon(0, 1920, true);
        let b = mon(1920, 1920, false);
        // Added: the bar on `a` stays, `b` gets a new one.
        assert_eq!(assign(&[a], &[a, b]), (vec![Some(0), None], vec![]));
        // Removed: the bar on `b` closes, the one on `a` stays.
        assert_eq!(assign(&[a, b], &[a]), (vec![Some(0)], vec![1]));
        assert_eq!(assign(&[b, a], &[a]), (vec![Some(1)], vec![0]));
        // Everything gone and back.
        assert_eq!(assign(&[a, b], &[]), (vec![], vec![0, 1]));
        assert_eq!(assign(&[], &[a, b]), (vec![None, None], vec![]));
    }

    #[test]
    fn bars_move_instead_of_being_rebuilt() {
        let a = mon(0, 1920, true);
        let b = mon(1920, 1920, false);
        // The other screen became primary (Main mode): the one bar moves there.
        let b_main = Mon { primary: true, ..b };
        let a_side = Mon {
            primary: false,
            ..a
        };
        let t = targets(&[a_side, b_main], BarScreens::Main, false, (0.0, 0.0), None);
        assert_eq!(assign(&[a], &t), (vec![Some(0)], vec![]));
        // A new resolution on one screen: its bar is reused, the other keeps its own.
        let b_big = Mon { w: 2560, ..b };
        assert_eq!(
            assign(&[a, b], &[a, b_big]),
            (vec![Some(0), Some(1)], vec![])
        );
        // Only the scale changed: same place, same bar.
        let a_150 = Mon { scale: 1.5, ..a };
        assert_eq!(
            assign(&[b, a], &[a_150, b]),
            (vec![Some(1), Some(0)], vec![])
        );
    }

    #[test]
    fn contains_is_half_open() {
        let a = mon(0, 1920, true);
        assert!(a.contains(0.0, 0.0) && a.contains(1919.0, 1079.0));
        assert!(!a.contains(1920.0, 0.0) && !a.contains(0.0, 1080.0) && !a.contains(-1.0, 5.0));
    }
}
