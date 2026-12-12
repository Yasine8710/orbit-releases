//! An app started from the bar: the island shows it opening until its first window appears. Pure and timed by the caller (`now` in
//! milliseconds from any fixed start), so the bar thread only feeds it the windows it lists.
//!
//! A launch is done when a window shows up that was not open when it started, or another window takes the keyboard (an app that
//! runs once only brings its old window forward). Any window counts: a pinned shortcut's window belongs to another program than the
//! `.lnk`, and a Store app's to the shared host, so the program cannot be matched by path. The bar never takes the keyboard, so the
//! only other way the window in front changes is the user moving on, which ends the wait just as well.
use std::collections::HashSet;

/// How long the island waits for the first window before it lets the launch go quietly.
pub const LAUNCH_WAIT_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    Waiting,
    Opened,
    TimedOut,
}

#[derive(Debug, Clone)]
pub struct Launch {
    before: HashSet<i64>,
    front: i64,
    since: u64,
}

impl Launch {
    /// `open` is every window listed when the app was started, `front` the one that had the keyboard.
    pub fn new(open: &[i64], front: i64, now: u64) -> Self {
        Launch {
            before: open.iter().copied().collect(),
            front,
            since: now,
        }
    }

    pub fn step(&self, open: &[i64], front: i64, now: u64) -> Seen {
        if open.iter().any(|h| !self.before.contains(h)) || (front != 0 && front != self.front) {
            Seen::Opened
        } else if now.saturating_sub(self.since) >= LAUNCH_WAIT_MS {
            Seen::TimedOut
        } else {
            Seen::Waiting
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_window_ends_the_launch() {
        let l = Launch::new(&[1, 2], 1, 100);
        assert_eq!(l.step(&[1, 2], 1, 400), Seen::Waiting);
        assert_eq!(
            l.step(&[2], 1, 700),
            Seen::Waiting,
            "a window closing is not the app"
        );
        assert_eq!(l.step(&[1, 2, 9], 1, 900), Seen::Opened);
    }

    #[test]
    fn an_app_that_runs_once_brings_its_window_forward() {
        let l = Launch::new(&[1, 2], 1, 0);
        assert_eq!(
            l.step(&[1, 2], 0, 300),
            Seen::Waiting,
            "no window in front for a moment"
        );
        assert_eq!(l.step(&[1, 2], 2, 600), Seen::Opened);
    }

    #[test]
    fn it_gives_up_after_the_wait() {
        let l = Launch::new(&[], 0, 0);
        assert_eq!(l.step(&[], 0, LAUNCH_WAIT_MS - 1), Seen::Waiting);
        assert_eq!(l.step(&[], 0, LAUNCH_WAIT_MS), Seen::TimedOut);
        // A window that arrives on the last look still counts as opened.
        assert_eq!(l.step(&[5], 0, LAUNCH_WAIT_MS + 50), Seen::Opened);
    }

    #[test]
    fn a_clock_going_back_never_times_out() {
        let l = Launch::new(&[], 0, 5000);
        assert_eq!(l.step(&[], 0, 10), Seen::Waiting);
    }
}
