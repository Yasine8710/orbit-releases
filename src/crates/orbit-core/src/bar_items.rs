//! What the Orbit Bar lists as its taskbar apps, and the clipboard history it keeps. Pure logic: no OS, no UI.

use crate::bar::Pinned;
use serde::Serialize;

/// One open window, as the Windows layer reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct WinInfo {
    pub hwnd: i64,
    pub title: String,
    /// Full path of the program that owns the window; empty when it cannot be read.
    pub exe: String,
}

/// One icon in the apps list: a pinned program, a running program (all its windows together), or both.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppItem {
    /// Stable identity: the program path in lower case, or `hwnd:<n>` when the program is unknown.
    pub key: String,
    pub name: String,
    /// Path to launch or to take the icon from; empty when unknown.
    pub exe: String,
    pub pinned: bool,
    pub running: bool,
    /// One of its windows has the keyboard.
    pub active: bool,
    pub windows: Vec<i64>,
    /// The title of each window, in the same order as `windows`.
    pub titles: Vec<String>,
    pub title: String,
}

/// Lower-case letters and digits only, so "Google Chrome" and "chrome.exe" compare alike.
fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Whether a notification's app name belongs to a bar app (by name: one contains the other, at least 3 letters each).
pub fn same_app(app: &str, toast_app: &str) -> bool {
    let (a, b) = (norm(app), norm(toast_app));
    a.chars().count() >= 3 && b.chars().count() >= 3 && (a.contains(&b) || b.contains(&a))
}

/// Unread notifications per bar app: `apps` are `(key, name)`, `toasts` are `(id, sending app's name)`. A notification the user has
/// already seen (`acked`) is not counted, and one that matches no bar app is not counted anywhere.
pub fn unread_counts(
    apps: &[(String, String)],
    toasts: &[(u32, String)],
    acked: &std::collections::HashSet<u32>,
) -> std::collections::HashMap<String, u32> {
    let mut out = std::collections::HashMap::new();
    for (id, from) in toasts {
        if acked.contains(id) {
            continue;
        }
        if let Some((key, _)) = apps.iter().find(|(_, name)| same_app(name, from)) {
            *out.entry(key.clone()).or_insert(0) += 1;
        }
    }
    out
}

/// A readable name from a program path: `C:\Program Files\Foo\foo.exe` gives `foo`.
pub fn name_from_path(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = match file.rsplit_once('.') {
        Some((s, ext)) if !s.is_empty() && ext.len() <= 4 => s,
        _ => file,
    };
    stem.to_string()
}

fn key_for(w: &WinInfo) -> String {
    if w.exe.is_empty() {
        format!("hwnd:{}", w.hwnd)
    } else {
        w.exe.to_lowercase()
    }
}

/// Builds the apps list. Pinned programs come first in the order they were pinned; the other running programs follow in the order
/// they were first seen (`order` remembers that, so icons do not move around when the user switches windows).
pub fn build_apps(
    pinned: &[Pinned],
    wins: &[WinInfo],
    foreground: i64,
    order: &mut Vec<String>,
) -> Vec<AppItem> {
    // Group the windows by program, keeping the order they were listed in.
    let mut groups: Vec<(String, Vec<&WinInfo>)> = Vec::new();
    for w in wins {
        let key = key_for(w);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(w),
            None => groups.push((key, vec![w])),
        }
    }
    // Forget programs that are gone, remember new ones.
    order.retain(|k| groups.iter().any(|(g, _)| g == k));
    for (k, _) in &groups {
        if !order.contains(k) {
            order.push(k.clone());
        }
    }

    let item =
        |key: String, name: String, exe: String, pinned: bool, ws: Option<&Vec<&WinInfo>>| {
            let windows: Vec<i64> = ws
                .map(|v| v.iter().map(|w| w.hwnd).collect())
                .unwrap_or_default();
            let titles: Vec<String> = ws
                .map(|v| v.iter().map(|w| w.title.clone()).collect())
                .unwrap_or_default();
            AppItem {
                key,
                name,
                exe,
                pinned,
                running: !windows.is_empty(),
                active: windows.contains(&foreground),
                title: ws
                    .and_then(|v| v.first())
                    .map(|w| w.title.clone())
                    .unwrap_or_default(),
                windows,
                titles,
            }
        };

    let mut out: Vec<AppItem> = Vec::new();
    for p in pinned {
        let key = p.path.to_lowercase();
        let ws = groups.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
        out.push(item(key, p.name.clone(), p.path.clone(), true, ws));
    }
    let mut rest: Vec<&(String, Vec<&WinInfo>)> = groups
        .iter()
        .filter(|(k, _)| !out.iter().any(|i| i.key == *k))
        .collect();
    rest.sort_by_key(|(k, _)| order.iter().position(|o| o == k).unwrap_or(usize::MAX));
    for (k, ws) in rest {
        let exe = ws.first().map(|w| w.exe.clone()).unwrap_or_default();
        let name = if exe.is_empty() {
            ws.first().map(|w| w.title.clone()).unwrap_or_default()
        } else {
            name_from_path(&exe)
        };
        out.push(item(k.clone(), name, exe, false, Some(ws)));
    }
    out
}

/// What happened to the battery since the last look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryEvent {
    /// The charger was connected.
    Plugged,
    /// The charger was disconnected.
    Unplugged,
    /// At or below 20 % and not charging (told once per discharge).
    Low,
    /// At or below 10 % and not charging (told once per discharge).
    Critical,
    /// Charged to 100 % while plugged in (told once per charge).
    Full,
}

/// Watches battery samples and says when something worth telling the user happened. The first sample only sets the starting point.
#[derive(Debug, Default)]
pub struct BatteryWatch {
    last: Option<(u32, bool)>,
    told_low: bool,
    told_critical: bool,
    told_full: bool,
}

impl BatteryWatch {
    pub fn update(&mut self, percent: u32, charging: bool) -> Option<BatteryEvent> {
        let prev = self.last.replace((percent, charging));
        let (_, was_charging) = prev?;
        if charging != was_charging {
            if charging {
                self.told_low = false;
                self.told_critical = false;
                return Some(BatteryEvent::Plugged);
            }
            self.told_full = false;
            return Some(BatteryEvent::Unplugged);
        }
        if charging {
            if percent >= 100 && !self.told_full {
                self.told_full = true;
                return Some(BatteryEvent::Full);
            }
            return None;
        }
        if percent <= 10 && !self.told_critical {
            self.told_critical = true;
            self.told_low = true;
            return Some(BatteryEvent::Critical);
        }
        if percent <= 20 && !self.told_low {
            self.told_low = true;
            return Some(BatteryEvent::Low);
        }
        None
    }
}

/// The longest text kept in the history, in characters. Longer copies (a whole document) are ignored.
pub const CLIP_MAX_CHARS: usize = 4000;
/// How many entries are kept.
pub const CLIP_CAP: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipItem {
    pub id: u64,
    pub text: String,
    pub pinned: bool,
}

/// The last things copied, newest first, kept in memory only. Pinned entries stay until unpinned or cleared with `clear_all`.
#[derive(Debug, Default)]
pub struct ClipHistory {
    items: Vec<ClipItem>,
    next: u64,
}

impl ClipHistory {
    /// Adds a copy. Empty or very long text is ignored; text already in the list moves to the top (keeping its pin).
    pub fn push(&mut self, text: &str) {
        if text.trim().is_empty() || text.chars().count() > CLIP_MAX_CHARS {
            return;
        }
        let pinned = match self.items.iter().position(|i| i.text == text) {
            Some(at) => self.items.remove(at).pinned,
            None => false,
        };
        self.next += 1;
        self.items.insert(
            0,
            ClipItem {
                id: self.next,
                text: text.to_string(),
                pinned,
            },
        );
        while self.items.len() > CLIP_CAP {
            // Drop the oldest entry that is not pinned; if all are pinned, drop the oldest.
            let at = self
                .items
                .iter()
                .rposition(|i| !i.pinned)
                .unwrap_or(self.items.len() - 1);
            self.items.remove(at);
        }
    }

    pub fn items(&self) -> &[ClipItem] {
        &self.items
    }

    pub fn text_of(&self, id: u64) -> Option<&str> {
        self.items
            .iter()
            .find(|i| i.id == id)
            .map(|i| i.text.as_str())
    }

    pub fn toggle_pin(&mut self, id: u64) {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.pinned = !i.pinned;
        }
    }

    /// Removes everything except pinned entries.
    pub fn clear(&mut self) {
        self.items.retain(|i| i.pinned);
    }

    /// Removes everything, pinned included (switching the history off).
    pub fn clear_all(&mut self) {
        self.items.clear();
    }
}

/// 100 ns ticks between 1601-01-01 (Windows `DateTime`) and 1970-01-01 (Unix time).
const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

/// A media session's timeline as Windows gives it (start, end and position as 100 ns `TimeSpan` ticks, the last update as a
/// `DateTime`) turned into `(position, length, updated)` in milliseconds: the position counted from the start and kept inside
/// the track, the length 0 when the player gives none (a live stream), and `updated` the Unix time the player last reported
/// the position (None when it never did). Players report the position only now and then, so the page moves it on from `updated`.
pub fn media_timeline(start: i64, end: i64, pos: i64, updated: i64) -> (u64, u64, Option<u64>) {
    let ms = |t: i64| (t.max(0) / 10_000) as u64;
    let len = ms(end.saturating_sub(start));
    let at = ms(pos.saturating_sub(start)).min(len);
    let upd = (updated > UNIX_EPOCH_TICKS).then(|| ms(updated - UNIX_EPOCH_TICKS));
    (at, len, upd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_timeline_counts_from_the_start_and_stays_in_the_track() {
        // 3:45 track, at 1:24, no update time.
        assert_eq!(
            media_timeline(0, 2_250_000_000, 840_000_000, 0),
            (84_000, 225_000, None)
        );
        // A timeline that does not start at 0.
        assert_eq!(
            media_timeline(50_000_000, 150_000_000, 70_000_000, 0),
            (2_000, 10_000, None)
        );
        // A position past the end or before the start is kept inside.
        assert_eq!(media_timeline(0, 100_000_000, 900_000_000, 0).0, 10_000);
        assert_eq!(media_timeline(10_000_000, 100_000_000, 0, 0).0, 0);
        // A live stream (no length) has no position, and negative ticks never wrap round.
        assert_eq!(media_timeline(0, 0, 500_000_000, 0), (0, 0, None));
        assert_eq!(media_timeline(-5, -10, -1, -1), (0, 0, None));
    }

    #[test]
    fn media_timeline_turns_the_update_time_into_unix_ms() {
        // 2026-01-01T00:00:00Z is 1_767_225_600 s after 1970.
        let t = UNIX_EPOCH_TICKS + 1_767_225_600 * 10_000_000 + 2_500_000;
        assert_eq!(
            media_timeline(0, 10_000_000, 0, t).2,
            Some(1_767_225_600_250)
        );
        assert_eq!(media_timeline(0, 10_000_000, 0, UNIX_EPOCH_TICKS).2, None);
    }

    fn w(hwnd: i64, exe: &str, title: &str) -> WinInfo {
        WinInfo {
            hwnd,
            title: title.into(),
            exe: exe.into(),
        }
    }

    fn pin(name: &str, path: &str) -> Pinned {
        Pinned {
            name: name.into(),
            path: path.into(),
        }
    }

    #[test]
    fn notifications_are_matched_to_bar_apps_by_name() {
        assert!(same_app("chrome", "Google Chrome"));
        assert!(same_app("Discord", "Discord"));
        assert!(same_app("WhatsApp", "WhatsApp"));
        assert!(!same_app("chrome", "Mail"));
        assert!(!same_app("ab", "abc"), "a very short name matches nothing");
        let apps = vec![
            ("c:/chrome.exe".to_string(), "chrome".to_string()),
            ("c:/discord.exe".to_string(), "Discord".to_string()),
        ];
        let toasts = vec![
            (1, "Google Chrome".to_string()),
            (2, "Google Chrome".to_string()),
            (3, "Discord".to_string()),
            (4, "Mail".to_string()),
        ];
        let none = std::collections::HashSet::new();
        let got = unread_counts(&apps, &toasts, &none);
        assert_eq!(got.get("c:/chrome.exe"), Some(&2));
        assert_eq!(got.get("c:/discord.exe"), Some(&1));
        assert_eq!(got.len(), 2, "Mail has no app on the bar");
        // Seen notifications are not counted.
        let seen: std::collections::HashSet<u32> = [1, 3].into_iter().collect();
        let got = unread_counts(&apps, &toasts, &seen);
        assert_eq!(got.get("c:/chrome.exe"), Some(&1));
        assert!(!got.contains_key("c:/discord.exe"));
    }

    #[test]
    fn names_come_from_the_file() {
        assert_eq!(name_from_path("C:\\Program Files\\Foo\\foo.exe"), "foo");
        assert_eq!(name_from_path("C:/x/Bar.App.exe"), "Bar.App");
        assert_eq!(name_from_path("noext"), "noext");
        assert_eq!(name_from_path(""), "");
    }

    #[test]
    fn windows_of_one_program_share_an_icon() {
        let mut order = vec![];
        let wins = [
            w(1, "C:\\a\\edit.exe", "one"),
            w(2, "C:\\a\\Edit.exe", "two"),
            w(3, "C:\\b\\web.exe", "tab"),
        ];
        let apps = build_apps(&[], &wins, 2, &mut order);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].windows, vec![1, 2]);
        assert!(apps[0].active && !apps[1].active);
        assert_eq!(apps[0].name, "edit");
        assert!(apps.iter().all(|a| a.running && !a.pinned));
    }

    #[test]
    fn each_window_keeps_its_title_in_order() {
        let mut order = vec![];
        let wins = [w(1, r"C:\a\edit.exe", "one"), w(2, r"C:\a\edit.exe", "two")];
        let apps = build_apps(&[], &wins, 0, &mut order);
        assert_eq!(apps[0].titles, vec!["one", "two"]);
        let none = build_apps(&[pin("Notes", r"C:\n\notes.exe")], &[], 0, &mut order);
        assert!(none[0].titles.is_empty());
    }

    #[test]
    fn pinned_come_first_and_show_running_state() {
        let mut order = vec![];
        let pins = [
            pin("Notes", "C:\\n\\notes.exe"),
            pin("Mail", "C:\\m\\mail.exe"),
        ];
        let wins = [
            w(1, "C:\\b\\web.exe", "tab"),
            w(2, "c:\\m\\MAIL.exe", "inbox"),
        ];
        let apps = build_apps(&pins, &wins, 0, &mut order);
        assert_eq!(
            apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            ["Notes", "Mail", "web"]
        );
        assert!(!apps[0].running && apps[0].pinned);
        assert!(apps[1].running && apps[1].pinned);
        assert_eq!(apps[1].windows, vec![2]);
        assert!(!apps[2].pinned && apps[2].running);
    }

    #[test]
    fn running_programs_keep_the_order_they_were_first_seen() {
        let mut order = vec![];
        let a = w(1, "C:\\a.exe", "a");
        let b = w(2, "C:\\b.exe", "b");
        let first = build_apps(&[], &[a.clone(), b.clone()], 1, &mut order);
        assert_eq!(first[0].name, "a");
        // The user switches to b: Windows lists b first, but the icons must not swap.
        let second = build_apps(&[], &[b.clone(), a.clone()], 2, &mut order);
        assert_eq!(
            second.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(second[1].active);
        // A new program goes last; a closed one disappears from the memory.
        let c = w(3, "C:\\c.exe", "c");
        let third = build_apps(&[], &[c, b], 0, &mut order);
        assert_eq!(
            third.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(),
            ["b", "c"]
        );
        assert_eq!(order.len(), 2);
    }

    #[test]
    fn a_window_with_no_known_program_is_its_own_icon() {
        let mut order = vec![];
        let apps = build_apps(
            &[],
            &[w(7, "", "Mystery"), w(8, "", "Other")],
            0,
            &mut order,
        );
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].name, "Mystery");
        assert_eq!(apps[0].key, "hwnd:7");
    }

    #[test]
    fn battery_watch_tells_plugging_and_unplugging() {
        let mut w = BatteryWatch::default();
        assert_eq!(w.update(50, false), None); // the first sample is only the starting point
        assert_eq!(w.update(50, true), Some(BatteryEvent::Plugged));
        assert_eq!(w.update(51, true), None);
        assert_eq!(w.update(51, false), Some(BatteryEvent::Unplugged));
    }

    #[test]
    fn battery_watch_warns_once_per_discharge() {
        let mut w = BatteryWatch::default();
        w.update(30, false);
        assert_eq!(w.update(20, false), Some(BatteryEvent::Low));
        assert_eq!(w.update(19, false), None);
        assert_eq!(w.update(10, false), Some(BatteryEvent::Critical));
        assert_eq!(w.update(9, false), None);
        // Charging and discharging again warns again.
        assert_eq!(w.update(9, true), Some(BatteryEvent::Plugged));
        assert_eq!(w.update(9, false), Some(BatteryEvent::Unplugged));
        assert_eq!(w.update(8, false), Some(BatteryEvent::Critical));
    }

    #[test]
    fn battery_watch_goes_straight_to_critical_when_already_very_low() {
        let mut w = BatteryWatch::default();
        w.update(15, false);
        assert_eq!(w.update(8, false), Some(BatteryEvent::Critical));
        assert_eq!(w.update(7, false), None);
    }

    #[test]
    fn battery_watch_tells_full_once_per_charge() {
        let mut w = BatteryWatch::default();
        w.update(98, true);
        assert_eq!(w.update(99, true), None);
        assert_eq!(w.update(100, true), Some(BatteryEvent::Full));
        assert_eq!(w.update(100, true), None);
        assert_eq!(w.update(100, false), Some(BatteryEvent::Unplugged));
        assert_eq!(w.update(100, true), Some(BatteryEvent::Plugged));
        assert_eq!(w.update(100, true), Some(BatteryEvent::Full));
    }

    #[test]
    fn clip_history_keeps_newest_first_and_dedupes() {
        let mut h = ClipHistory::default();
        h.push("one");
        h.push("two");
        h.push("one");
        let texts: Vec<&str> = h.items().iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, ["one", "two"]);
    }

    #[test]
    fn clip_history_ignores_empty_and_huge() {
        let mut h = ClipHistory::default();
        h.push("   ");
        h.push("");
        h.push(&"x".repeat(CLIP_MAX_CHARS + 1));
        assert!(h.items().is_empty());
        h.push(&"x".repeat(CLIP_MAX_CHARS));
        assert_eq!(h.items().len(), 1);
    }

    #[test]
    fn clip_history_is_capped_and_keeps_pins() {
        let mut h = ClipHistory::default();
        h.push("keep me");
        let id = h.items()[0].id;
        h.toggle_pin(id);
        for i in 0..(CLIP_CAP + 5) {
            h.push(&format!("item {i}"));
        }
        assert_eq!(h.items().len(), CLIP_CAP);
        assert!(h.items().iter().any(|i| i.text == "keep me" && i.pinned));
    }

    #[test]
    fn clip_history_repush_keeps_the_pin_and_clear_keeps_pins() {
        let mut h = ClipHistory::default();
        h.push("a");
        h.push("b");
        let a = h.items().iter().find(|i| i.text == "a").unwrap().id;
        h.toggle_pin(a);
        h.push("a");
        assert!(h.items()[0].pinned);
        h.clear();
        assert_eq!(h.items().len(), 1);
        assert_eq!(h.text_of(h.items()[0].id), Some("a"));
        h.clear_all();
        assert!(h.items().is_empty());
    }
}
