//! Mouse wheel to ring steps. One notch (120) is one step; touchpads and smooth wheels send
//! smaller deltas, which add up until they make a notch.

pub const NOTCH: i32 = 120;

/// Adds wheel deltas and hands out whole steps. Positive steps mean wheel up (previous action).
#[derive(Default)]
pub struct WheelSteps {
    rest: i32,
}

impl WheelSteps {
    pub fn add(&mut self, delta: i32) -> i32 {
        if delta == 0 {
            return 0;
        }
        if delta.signum() != self.rest.signum() {
            self.rest = 0; // turning the wheel the other way starts a fresh notch
        }
        self.rest = self.rest.saturating_add(delta);
        let steps = self.rest / NOTCH;
        self.rest -= steps * NOTCH;
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_notch_is_one_step() {
        let mut w = WheelSteps::default();
        assert_eq!(w.add(120), 1);
        assert_eq!(w.add(-120), -1);
        assert_eq!(w.add(-240), -2);
    }

    #[test]
    fn small_deltas_add_up() {
        let mut w = WheelSteps::default();
        assert_eq!(w.add(40), 0);
        assert_eq!(w.add(40), 0);
        assert_eq!(w.add(40), 1);
        assert_eq!(w.add(100), 0);
        assert_eq!(w.add(100), 1); // 200 = one step, 80 left over
    }

    #[test]
    fn reversing_drops_the_partial_notch() {
        let mut w = WheelSteps::default();
        assert_eq!(w.add(90), 0);
        assert_eq!(w.add(-60), 0);
        assert_eq!(w.add(0), 0); // no delta keeps the partial notch
        assert_eq!(w.add(-60), -1);
    }
}
