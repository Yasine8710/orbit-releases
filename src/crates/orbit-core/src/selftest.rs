//! What each answer from Windows means for Settings, Orbit Bar, "Check my PC". The calls themselves live in orbit-app; this
//! turns their raw answers into one row per check (`ok`, a `code` the page words, and a part that changes), so the rules are
//! testable on any machine.
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub ok: bool,
    pub code: &'static str,
    /// The part of the message that changes (a title, a shortcut); empty when there is none.
    pub data: String,
}

fn row(id: &'static str, ok: bool, code: &'static str, data: &str) -> Check {
    Check {
        id,
        ok,
        code,
        data: data.to_string(),
    }
}

/// `access` is "allowed", "denied", "unspecified" or anything else for "Windows does not offer it".
pub fn notifications(access: &str) -> Check {
    match access {
        "allowed" => row("notifications", true, "allowed", ""),
        "denied" => row("notifications", false, "denied", ""),
        "unspecified" => row("notifications", false, "undecided", ""),
        _ => row("notifications", false, "unavailable", ""),
    }
}

/// `reachable`: Windows answered for the media sessions. `playing`: the title of what it found, if anything.
pub fn media(reachable: bool, playing: Option<&str>) -> Check {
    match (reachable, playing) {
        (false, _) => row("media", false, "unreachable", ""),
        (true, Some(title)) => row("media", true, "found", title),
        (true, None) => row("media", true, "idle", ""),
    }
}

/// The detector ran; `busy` says a full screen app is in front right now. It can only be confirmed with one in front.
pub fn fullscreen(busy: bool) -> Check {
    row("fullscreen", true, if busy { "front" } else { "none" }, "")
}

/// The taskbar's hide setting was `before`, then set to the opposite and read back (`flipped`), then set back and read
/// (`restored`). It passes only when Windows took both changes.
pub fn taskbar(before: bool, flipped: bool, restored: bool) -> Check {
    let ok = flipped == !before && restored == before;
    row("taskbar", ok, if ok { "ok" } else { "refused" }, "")
}

/// `available`: with the bar on, the shortcut is bound; with it off, it could be bound just now.
pub fn shortcut(accel: &str, bar_on: bool, available: bool) -> Check {
    let keys = accel.replace("Control", "Ctrl");
    match (available, bar_on) {
        (true, true) => row("shortcut", true, "registered", &keys),
        (true, false) => row("shortcut", true, "free", &keys),
        (false, _) => row("shortcut", false, "taken", &keys),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_answers_map_to_codes() {
        assert!(notifications("allowed").ok);
        for (a, code) in [
            ("denied", "denied"),
            ("unspecified", "undecided"),
            ("unavailable", "unavailable"),
            ("", "unavailable"),
        ] {
            let c = notifications(a);
            assert!(!c.ok && c.code == code, "{a}");
        }
    }

    #[test]
    fn media_is_fine_when_reachable_even_if_nothing_plays() {
        assert_eq!(media(true, Some("Song")).data, "Song");
        assert!(media(true, None).ok && media(true, None).code == "idle");
        assert!(!media(false, Some("Song")).ok);
    }

    #[test]
    fn fullscreen_reports_what_it_sees() {
        assert_eq!(fullscreen(true).code, "front");
        assert_eq!(fullscreen(false).code, "none");
    }

    #[test]
    fn taskbar_round_trip_needs_both_changes_to_stick() {
        assert!(taskbar(false, true, false).ok);
        assert!(taskbar(true, false, true).ok);
        assert!(!taskbar(false, false, false).ok, "flip refused");
        assert!(!taskbar(false, true, true).ok, "restore refused");
    }

    #[test]
    fn shortcut_says_registered_free_or_taken() {
        assert_eq!(shortcut("Control+Alt+B", true, true).code, "registered");
        assert_eq!(shortcut("Control+Alt+B", false, true).code, "free");
        let c = shortcut("Control+Alt+B", true, false);
        assert!(!c.ok && c.code == "taken" && c.data == "Ctrl+Alt+B");
    }
}
