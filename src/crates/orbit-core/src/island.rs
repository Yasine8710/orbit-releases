//! The Fluid island's pointer logic: when it peeks, opens, counts down and folds. Pure and timed by the caller (`now` in
//! milliseconds from any fixed start), like `bar::Dwell`, so it runs on any machine and the hover thread only feeds it samples.
//!
//! Hidden to Peek: the pointer touches the compact pill. Peek to Open: a click (`force_open`), or, with open-on-hover, the pointer
//! resting on the pill for `HOVER_OPEN_MS`. Open to Leaving when the pointer leaves the bar; after the fold delay it closes, unless
//! the pointer comes back first. A bar
//! opened by hover folds faster (`HOVER_FOLD_MS`) until the user clicks inside it.

/// How long the pointer rests on the peeking island before open-on-hover opens it.
pub const HOVER_OPEN_MS: u64 = 500;
/// The wait before a bar opened by hovering folds once the pointer has left.
pub const HOVER_FOLD_MS: u64 = 600;
/// A pointer that slips off the pill for a moment does not drop the peek.
pub const PEEK_GRACE_MS: u64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FluidStep {
    None,
    /// The island peeks (true) or settles back (false).
    Peek(bool),
    Open,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Peek {
        since: u64,
        off: Option<u64>,
    },
    Open {
        by_hover: bool,
    },
    Leaving {
        since: u64,
        by_hover: bool,
        delay: u64,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct Fluid {
    phase: Phase,
    /// Resting on the peeking island opens it.
    pub open_on_hover: bool,
    /// The fold wait after a click-opened bar, in milliseconds.
    pub fold_ms: u64,
}

impl Fluid {
    pub fn new(open_on_hover: bool, fold_ms: u64) -> Fluid {
        Fluid {
            phase: Phase::Idle,
            open_on_hover,
            fold_ms,
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self.phase, Phase::Open { .. } | Phase::Leaving { .. })
    }

    /// Opens at once (a click on the pill, the shortcut, a notice). `Open` unless it already was.
    pub fn force_open(&mut self) -> FluidStep {
        let was = self.is_open();
        self.phase = Phase::Open { by_hover: false };
        if was {
            FluidStep::None
        } else {
            FluidStep::Open
        }
    }

    /// The user clicked inside the open bar: a hover-opened bar now folds like any other.
    pub fn interacted(&mut self) {
        match &mut self.phase {
            Phase::Open { by_hover } => *by_hover = false,
            Phase::Leaving {
                by_hover, delay, ..
            } if *by_hover => {
                *by_hover = false;
                *delay = self.fold_ms;
            }
            _ => {}
        }
    }

    /// Back to rest without a step (the bar was switched off, or a full screen app took the screen).
    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
    }

    /// One pointer sample. `over_pill`: on the compact pill. `over_bar`: on the open bar or its panel. `blocked`: a mouse button is
    /// down (dragging a window must not wake the island). `held`: the keyboard drives the bar, so the pointer being away does not
    /// fold it.
    pub fn step(
        &mut self,
        now: u64,
        over_pill: bool,
        over_bar: bool,
        blocked: bool,
        held: bool,
    ) -> FluidStep {
        match self.phase {
            Phase::Idle => {
                if over_pill && !blocked {
                    self.phase = Phase::Peek {
                        since: now,
                        off: None,
                    };
                    FluidStep::Peek(true)
                } else {
                    FluidStep::None
                }
            }
            Phase::Peek { since, off } => {
                if over_pill && !blocked {
                    if self.open_on_hover && now.saturating_sub(since) >= HOVER_OPEN_MS {
                        self.phase = Phase::Open { by_hover: true };
                        return FluidStep::Open;
                    }
                    self.phase = Phase::Peek { since, off: None };
                    FluidStep::None
                } else {
                    let left = off.unwrap_or(now);
                    if now.saturating_sub(left) >= PEEK_GRACE_MS {
                        self.phase = Phase::Idle;
                        FluidStep::Peek(false)
                    } else {
                        self.phase = Phase::Peek {
                            since,
                            off: Some(left),
                        };
                        FluidStep::None
                    }
                }
            }
            Phase::Open { by_hover } => {
                if over_bar || held {
                    FluidStep::None
                } else {
                    let delay = if by_hover {
                        HOVER_FOLD_MS
                    } else {
                        self.fold_ms
                    };
                    self.phase = Phase::Leaving {
                        since: now,
                        by_hover,
                        delay,
                    };
                    FluidStep::None
                }
            }
            Phase::Leaving {
                since,
                by_hover,
                delay,
            } => {
                if over_bar || held {
                    self.phase = Phase::Open { by_hover };
                    FluidStep::None
                } else if now.saturating_sub(since) >= delay {
                    self.phase = Phase::Idle;
                    FluidStep::Close
                } else {
                    FluidStep::None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(f: &mut Fluid, t: u64, pill: bool, bar: bool) -> FluidStep {
        f.step(t, pill, bar, false, false)
    }

    #[test]
    fn touching_the_pill_peeks_and_leaving_settles_after_a_grace() {
        let mut f = Fluid::new(false, 1500);
        assert_eq!(run(&mut f, 0, false, false), FluidStep::None);
        assert_eq!(run(&mut f, 10, true, false), FluidStep::Peek(true));
        assert_eq!(run(&mut f, 40, false, false), FluidStep::None, "grace");
        assert_eq!(
            run(&mut f, 80, true, false),
            FluidStep::None,
            "back in time"
        );
        assert_eq!(run(&mut f, 100, false, false), FluidStep::None);
        assert_eq!(run(&mut f, 230, false, false), FluidStep::Peek(false));
    }

    #[test]
    fn resting_alone_never_opens_without_open_on_hover() {
        let mut f = Fluid::new(false, 1500);
        run(&mut f, 0, true, false);
        for t in (30..5000).step_by(30) {
            assert_eq!(run(&mut f, t, true, false), FluidStep::None);
        }
        assert!(!f.is_open());
    }

    #[test]
    fn open_on_hover_opens_after_a_rest_and_folds_fast() {
        let mut f = Fluid::new(true, 1500);
        run(&mut f, 0, true, false);
        assert_eq!(run(&mut f, 400, true, false), FluidStep::None);
        assert_eq!(run(&mut f, 500, true, false), FluidStep::Open);
        assert_eq!(run(&mut f, 600, false, false), FluidStep::None);
        assert_eq!(run(&mut f, 1100, false, false), FluidStep::None);
        assert_eq!(run(&mut f, 1200, false, false), FluidStep::Close);
        assert!(!f.is_open());
    }

    #[test]
    fn a_click_opens_and_the_fold_waits_the_set_time() {
        let mut f = Fluid::new(true, 2000);
        run(&mut f, 0, true, false);
        assert_eq!(f.force_open(), FluidStep::Open);
        assert_eq!(f.force_open(), FluidStep::None);
        assert_eq!(run(&mut f, 100, false, true), FluidStep::None);
        assert_eq!(run(&mut f, 200, false, false), FluidStep::None);
        assert_eq!(run(&mut f, 2100, false, false), FluidStep::None);
        assert_eq!(run(&mut f, 2200, false, false), FluidStep::Close);
    }

    #[test]
    fn coming_back_keeps_the_bar_open() {
        let mut f = Fluid::new(false, 1500);
        f.force_open();
        run(&mut f, 0, false, false);
        assert_eq!(run(&mut f, 500, false, true), FluidStep::None);
        assert_eq!(run(&mut f, 3000, false, true), FluidStep::None);
        assert!(f.is_open());
    }

    #[test]
    fn interacting_makes_a_hover_opened_bar_fold_slowly() {
        let mut f = Fluid::new(true, 1500);
        run(&mut f, 0, true, false);
        run(&mut f, 500, true, false);
        f.interacted();
        assert_eq!(run(&mut f, 600, false, false), FluidStep::None);
        assert_eq!(
            run(&mut f, 2000, false, false),
            FluidStep::None,
            "waits the click-opened time"
        );
        assert_eq!(run(&mut f, 2100, false, false), FluidStep::Close);
        // Interacting while it waits stretches the wait too.
        let mut g = Fluid::new(true, 1500);
        run(&mut g, 0, true, false);
        run(&mut g, 500, true, false);
        run(&mut g, 600, false, false);
        g.interacted();
        assert_eq!(run(&mut g, 1300, false, false), FluidStep::None);
        assert_eq!(run(&mut g, 2100, false, false), FluidStep::Close);
    }

    #[test]
    fn a_held_button_or_the_keyboard_changes_nothing_by_accident() {
        let mut f = Fluid::new(false, 1500);
        assert_eq!(
            f.step(0, true, false, true, false),
            FluidStep::None,
            "dragging a window"
        );
        f.force_open();
        assert_eq!(
            f.step(10, false, false, false, true),
            FluidStep::None,
            "keyboard held"
        );
        assert_eq!(f.step(5000, false, false, false, true), FluidStep::None);
        assert!(f.is_open());
    }
}
