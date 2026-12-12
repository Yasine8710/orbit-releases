//! Orbit Bar: its settings (`bar.json`) and the hover logic that decides when it shows. Pure logic: no OS, no UI.
//!
//! The bar is hidden. Resting the pointer on the top edge starts a short ring next to the pointer; when the ring is full the bar
//! opens, and it closes a moment after the pointer leaves it. `Dwell` is that sequence as a state machine fed by the pointer.

use serde::{Deserialize, Serialize};

/// Every module the bar can show, in the order they are offered. Unknown names in a file are dropped.
// In the order the bar reads: start and programs, then find and chat, media, what is running, the PC's state, tools, time and settings.
pub const MODULES: [&str; 16] = [
    "start",
    "apps",
    "find",
    "chat",
    "media",
    "timer",
    "cpu",
    "ram",
    "volume",
    "wifi",
    "bluetooth",
    "battery",
    "clipboard",
    "toggles",
    "clock",
    "settings",
];

/// What a new bar shows: the taskbar essentials. The rest is switched on in Settings.
pub const DEFAULT_MODULES: [&str; 11] = [
    "start",
    "apps",
    "find",
    "media",
    "volume",
    "wifi",
    "bluetooth",
    "battery",
    "toggles",
    "clock",
    "settings",
];

/// The default keyboard shortcut of the bar.
pub const DEFAULT_SHORTCUT: &str = "Control+Alt+B";

/// How many programs can be pinned to the bar.
pub const MAX_PINNED: usize = 30;

/// Fluid island: the default wait before an open island folds once the pointer has left, and the allowed range, in milliseconds.
pub const DEFAULT_FOLD_MS: u32 = 1500;
pub const MIN_FOLD_MS: u32 = 300;
pub const MAX_FOLD_MS: u32 = 8000;

/// Version of the settings layout. Files written before the taskbar modules existed have none and get the default modules.
pub const LAYOUT: u32 = 2;

/// Height of the window that holds the bar and its shadow, in logical pixels. The page lays the bar out inside it.
pub const WINDOW_H: f64 = 68.0;

/// Height of the compact pill the island rests as, in logical pixels. Keep in step with the page.
pub const COMPACT_H: f64 = 26.0;

/// The tallest drop-down panel under the bar, in logical pixels. The window is tall enough for it from the start and never
/// resizes; the part that is visible and clickable is set with a window region.
pub const MAX_PANEL_H: f64 = 420.0;

/// Height of the strip the bar keeps free of windows in Always mode, in logical pixels (the island and the space above it).
pub const BAR_RESERVE_H: f64 = 56.0;

/// Space around the island inside its window (shadow and breathing room), each side, in logical pixels.
pub const ISLAND_MARGIN: f64 = 12.0;

/// How long the pointer must rest on the very top row before the ring starts.
pub const EDGE_DWELL_MS: u64 = 140;
/// How long the ring takes to fill, then the bar opens.
pub const RING_MS: u64 = 650;
/// How long the pointer may stay away from the bar before it closes.
pub const LEAVE_GRACE_MS: u64 = 600;
/// The top rows (physical pixels) that count as "the edge".
pub const EDGE_PX: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarTheme {
    Black,
    White,
}

/// How much the bar moves. `Auto` follows Windows' own "show animations" setting: lively, or off when Windows asks for less motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarMotion {
    #[default]
    Auto,
    Lively,
    /// No bounce and no extras: the bar still opens and closes smoothly.
    Calm,
    Off,
}

/// How the island behaves. Classic is the original: it opens after the pointer rests on the time and the ring fills. Fluid peeks
/// when the pointer touches it, opens on a click (or on a rest, if chosen), moves on a real spring and folds after a wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IslandStyle {
    #[default]
    Classic,
    Fluid,
}

/// How the bar shows up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarMode {
    /// Hidden at the top edge: rest the pointer there and a ring fills, then the bar opens.
    Hidden,
    /// Always on screen, like a taskbar, and it keeps its strip free of windows.
    Always,
}

/// The pinned programs in the order of `keys` (program paths in lower case, as the bar names them). A pin the list does not mention
/// keeps its place after the listed ones, and a key that matches no pin is ignored, so a stale list from the page does no harm.
pub fn reorder_pins(pins: &[Pinned], keys: &[String]) -> Vec<Pinned> {
    let mut out: Vec<Pinned> = Vec::with_capacity(pins.len());
    for k in keys {
        if let Some(p) = pins.iter().find(|p| p.path.to_lowercase() == *k) {
            if !out.contains(p) {
                out.push(p.clone());
            }
        }
    }
    for p in pins {
        if !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

/// A program pinned to the bar: it stays when closed and starts on click.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pinned {
    pub name: String,
    /// Full path of the program or shortcut.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BarConfig {
    /// The bar is opt-in: off until the user switches it on.
    pub enabled: bool,
    pub mode: BarMode,
    /// Which screens show a bar (the main one by default).
    pub screens: crate::screens::BarScreens,
    pub theme: BarTheme,
    pub motion: BarMotion,
    /// Classic or Fluid island (see `IslandStyle`).
    pub island: IslandStyle,
    /// Fluid only: resting the pointer on the peeking island opens it.
    pub open_on_hover: bool,
    /// Fluid only: how long, in milliseconds, the open island waits after the pointer leaves before it folds.
    pub fold_ms: u32,
    /// A small marker at the top of the screen while the bar is hidden, so the user knows it is there.
    pub indicator: bool,
    /// Keep a short list of what was copied (in memory only, never written to disk). Off until the user switches it on.
    pub clipboard_history: bool,
    /// In Always mode, set the Windows taskbar to hide itself while the bar is on (and give it back afterwards).
    pub hide_taskbar: bool,
    /// While the bar is on, a tap on the Windows key opens Orbit's Start from the bar instead of Windows' own.
    pub win_key: bool,
    /// While the bar is on, the volume keys change the volume without Windows' pop-up and the island shows it.
    pub volume_keys: bool,
    /// Show Windows notifications on the island. Off until the user switches it on: Windows then asks for permission.
    pub system_notifications: bool,
    /// While the bar shows notifications, Windows' own pop-ups are switched off (and given back afterwards), so a message appears
    /// in one place only.
    pub hide_toasts: bool,
    /// Settings written before notifications were on by default are moved over once (see `from_json`).
    pub notif_v: u32,
    /// The pill shows the next calendar event (from an .ics file) and downloads in progress. Both off until switched on.
    pub pill_events: bool,
    /// Path of the calendar file (.ics) the events are read from.
    pub pill_calendar: String,
    pub pill_downloads: bool,
    /// Global shortcut that opens the bar for keyboard use (arrows move, Enter chooses, Esc leaves).
    pub shortcut: String,
    /// The modules shown, in this order.
    pub modules: Vec<String>,
    pub pinned: Vec<Pinned>,
    pub layout: u32,
    /// The first-run card in Settings was answered or skipped.
    pub welcomed: bool,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: BarMode::Hidden,
            screens: Default::default(),
            theme: BarTheme::Black,
            motion: BarMotion::Auto,
            island: IslandStyle::Classic,
            open_on_hover: false,
            fold_ms: DEFAULT_FOLD_MS,
            indicator: true,
            clipboard_history: false,
            hide_taskbar: true,
            win_key: true,
            volume_keys: true,
            system_notifications: true,
            hide_toasts: true,
            notif_v: 1,
            pill_events: false,
            pill_calendar: String::new(),
            pill_downloads: false,
            shortcut: DEFAULT_SHORTCUT.into(),
            modules: DEFAULT_MODULES.iter().map(|m| m.to_string()).collect(),
            pinned: Vec::new(),
            layout: LAYOUT,
            welcomed: false,
        }
    }
}

impl BarConfig {
    /// Read from JSON text; anything unusable gives the defaults, never an error. Keys from older versions are ignored, and a file
    /// from before the taskbar modules existed (no `layout`) keeps its other settings but gets the default modules.
    pub fn from_json(text: &str) -> BarConfig {
        let Ok(mut v) = serde_json::from_str::<serde_json::Value>(text) else {
            return BarConfig::default();
        };
        if let Some(o) = v.as_object_mut() {
            if !o.contains_key("layout") {
                o.remove("modules");
            }
            // Notifications are on by default now: a file from before that is moved over once, then the choice is the user's.
            if !o.contains_key("notifV") {
                o.insert("systemNotifications".into(), true.into());
                o.insert("notifV".into(), 1.into());
            }
        }
        serde_json::from_value::<BarConfig>(v)
            .unwrap_or_default()
            .normalized()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Unknown and repeated modules removed (order kept), pinned programs checked, the layout version current.
    pub fn normalized(mut self) -> BarConfig {
        self.pill_calendar = self.pill_calendar.trim().to_string();
        if self.pill_calendar.chars().count() > 520 {
            self.pill_calendar.clear();
        }
        let mut seen: Vec<String> = Vec::new();
        for m in self.modules {
            if MODULES.contains(&m.as_str()) && !seen.contains(&m) {
                seen.push(m);
            }
        }
        self.modules = seen;
        let mut pins: Vec<Pinned> = Vec::new();
        for p in self.pinned {
            let key = p.path.to_lowercase();
            let ok = !p.name.trim().is_empty()
                && p.name.chars().count() <= 80
                && !p.path.trim().is_empty()
                && p.path.chars().count() <= 520
                && !pins.iter().any(|q| q.path.to_lowercase() == key);
            if ok && pins.len() < MAX_PINNED {
                pins.push(p);
            }
        }
        self.pinned = pins;
        self.layout = LAYOUT;
        self.fold_ms = self.fold_ms.clamp(MIN_FOLD_MS, MAX_FOLD_MS);
        if self.shortcut.trim().is_empty() || self.shortcut.chars().count() > 60 {
            self.shortcut = DEFAULT_SHORTCUT.into();
        }
        self
    }
}

/// Where the pointer is relative to the bar's screen edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// The very top row of the screen.
    Edge,
    /// Below the edge but still inside the strip the bar occupies when open.
    Strip,
    Away,
}

/// The zone of a pointer at (`cx`, `cy`) for a monitor at (`mx`, `my`) that is `mw` wide, with a bar strip `strip` pixels tall.
/// All values are physical pixels. A pointer on another monitor is `Away`.
pub fn zone_for(cx: f64, cy: f64, mx: f64, my: f64, mw: f64, strip: f64) -> Zone {
    let rel = cy - my;
    if cx < mx || cx >= mx + mw || rel < 0.0 {
        Zone::Away
    } else if rel <= EDGE_PX {
        Zone::Edge
    } else if rel <= strip {
        Zone::Strip
    } else {
        Zone::Away
    }
}

/// The window an open bar needs: as wide as the island (`island` logical pixels) plus its margins, never wider than the monitor,
/// centred on `center` (the pointer) but kept on the monitor. Returns (left edge, width) in physical pixels for a monitor at
/// `mx` that is `mw` wide.
pub fn island_bounds(mx: f64, mw: f64, island: f64, scale: f64, center: f64) -> (f64, f64) {
    let w = ((island + 2.0 * ISLAND_MARGIN) * scale).min(mw);
    let x = (center - w / 2.0).floor().clamp(mx, mx + mw - w);
    (x, w)
}

/// The zone of a pointer for the compact pill. The bar opens only from the part of the pill that shows the time (`left`, `width`
/// in logical pixels from the screen's left edge, as the page measured it): `Edge` while the pointer is on it, `Away` anywhere else.
/// A few pixels around it count too, so a pointer that stops on the very border still opens it. All pointer values are physical
/// pixels for a monitor at (`mx`, `my`).
pub fn pill_zone(cx: f64, cy: f64, mx: f64, my: f64, left: f64, width: f64, scale: f64) -> Zone {
    let l = mx + left * scale - 3.0;
    let r = mx + (left + width) * scale + 3.0;
    let rel = cy - my;
    // The pill is taller while it shows what is playing, so the time sits a little lower: allow for it.
    if cx >= l && cx <= r && rel >= 0.0 && rel <= (COMPACT_H + 12.0) * scale {
        Zone::Edge
    } else {
        Zone::Away
    }
}

/// Whether a window is a full screen window that the bar must keep out of the way of: it covers its whole monitor, has no title bar
/// (a maximized window has one; games, players and a browser in full screen do not), and is not the desktop or the taskbar.
/// Rectangles are (left, top, right, bottom); `style` is the window style bits.
pub fn covers_screen(
    win: (i32, i32, i32, i32),
    monitor: (i32, i32, i32, i32),
    style: u32,
    class: &str,
) -> bool {
    const WS_CAPTION: u32 = 0x00C0_0000;
    if matches!(
        class,
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    ) {
        return false;
    }
    style & WS_CAPTION == 0
        && win.0 <= monitor.0
        && win.1 <= monitor.1
        && win.2 >= monitor.2
        && win.3 >= monitor.3
}

/// How many starts in a row may fail to become healthy before Orbit starts in safe mode (the bar off, the Windows taskbar back).
pub const BOOT_LIMIT: u32 = 2;

/// Reads the start counter file (`{"starts": n}`); anything unreadable counts as 0.
pub fn parse_starts(text: &str) -> u32 {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| v["starts"].as_u64())
        .unwrap_or(0)
        .min(1000) as u32
}

pub fn starts_json(n: u32) -> String {
    format!("{{\"starts\":{n}}}")
}

/// Decides at start-up from the counter found: `(safe, counter to write)`. Every start with the bar on adds one; a start that stays
/// up for a while, or ends cleanly, writes 0 again. So two starts in a row that die early (a crash loop) make the next one safe,
/// and the safe start resets the counter.
pub fn boot_guard(starts: u32) -> (bool, u32) {
    if starts >= BOOT_LIMIT {
        (true, 0)
    } else {
        (false, starts + 1)
    }
}

/// What the window must do after a pointer sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    None,
    /// Show the ring next to the pointer.
    Ring,
    CancelRing,
    Open,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Dwelling(u64),
    Ringing(u64),
    Open,
    Leaving(u64),
}

#[derive(Debug, Clone, Copy)]
pub struct Dwell {
    phase: Phase,
}

impl Default for Dwell {
    fn default() -> Self {
        Dwell { phase: Phase::Idle }
    }
}

impl Dwell {
    /// The bar is open (or about to close).
    pub fn is_open(&self) -> bool {
        matches!(self.phase, Phase::Open | Phase::Leaving(_))
    }

    pub fn is_ringing(&self) -> bool {
        matches!(self.phase, Phase::Ringing(_))
    }

    /// Opens at once (a click on the compact pill), without the ring. Returns `Step::Open` unless it already was open.
    pub fn force_open(&mut self) -> Step {
        let was_open = self.is_open();
        self.phase = Phase::Open;
        if was_open {
            Step::None
        } else {
            Step::Open
        }
    }

    /// Back to hidden without a step, for when the bar is switched off or hidden by a full screen app.
    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
    }

    /// Feed one pointer sample. `now` is milliseconds from any fixed start. `blocked` is true while a mouse button is down
    /// (dragging a window to the edge must not open the bar): it stops the bar from starting or finishing a ring.
    pub fn step(&mut self, now: u64, zone: Zone, blocked: bool) -> Step {
        match self.phase {
            Phase::Idle => {
                if zone == Zone::Edge && !blocked {
                    self.phase = Phase::Dwelling(now);
                }
                Step::None
            }
            Phase::Dwelling(since) => {
                if zone != Zone::Edge || blocked {
                    self.phase = Phase::Idle;
                    Step::None
                } else if now.saturating_sub(since) >= EDGE_DWELL_MS {
                    self.phase = Phase::Ringing(now);
                    Step::Ring
                } else {
                    Step::None
                }
            }
            Phase::Ringing(since) => {
                if zone == Zone::Away || blocked {
                    self.phase = Phase::Idle;
                    Step::CancelRing
                } else if now.saturating_sub(since) >= RING_MS {
                    self.phase = Phase::Open;
                    Step::Open
                } else {
                    Step::None
                }
            }
            Phase::Open => {
                if zone == Zone::Away {
                    self.phase = Phase::Leaving(now);
                }
                Step::None
            }
            Phase::Leaving(since) => {
                if zone != Zone::Away {
                    self.phase = Phase::Open;
                    Step::None
                } else if now.saturating_sub(since) >= LEAVE_GRACE_MS {
                    self.phase = Phase::Idle;
                    Step::Close
                } else {
                    Step::None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_are_off_black_and_complete() {
        let c = BarConfig::default();
        assert!(!c.enabled);
        assert_eq!(c.theme, BarTheme::Black);
        assert!(c.indicator);
        assert_eq!(c.modules.len(), DEFAULT_MODULES.len());
        assert_eq!(c.mode, BarMode::Hidden);
        assert!(!c.clipboard_history && c.pinned.is_empty() && c.hide_taskbar);
        assert_eq!(c.clone().normalized(), c);
    }

    #[test]
    fn config_empty_or_broken_text_gives_defaults() {
        assert_eq!(BarConfig::from_json("{}"), BarConfig::default());
        assert_eq!(BarConfig::from_json(""), BarConfig::default());
        assert_eq!(
            BarConfig::from_json("{\"theme\":\"purple\"}"),
            BarConfig::default()
        );
    }

    #[test]
    fn config_theme_and_old_keys() {
        let c = BarConfig::from_json("{\"theme\":\"white\",\"autohide\":true,\"height\":40}");
        assert_eq!(c.theme, BarTheme::White);
    }

    #[test]
    fn config_modules_drop_unknown_and_repeats_keep_order() {
        let c = BarConfig::from_json(
            "{\"layout\":2,\"modules\":[\"clock\",\"nope\",\"find\",\"clock\"]}",
        );
        assert_eq!(c.modules, vec!["clock", "find"]);
        assert!(BarConfig::from_json("{\"layout\":2,\"modules\":[]}")
            .modules
            .is_empty());
    }

    #[test]
    fn config_round_trips() {
        let c = BarConfig {
            enabled: true,
            mode: BarMode::Always,
            screens: crate::screens::BarScreens::All,
            theme: BarTheme::White,
            motion: BarMotion::Calm,
            island: IslandStyle::Fluid,
            open_on_hover: true,
            fold_ms: 2500,
            indicator: false,
            clipboard_history: true,
            hide_taskbar: false,
            win_key: false,
            volume_keys: false,
            system_notifications: true,
            hide_toasts: false,
            notif_v: 1,
            pill_events: true,
            pill_calendar: "C:/cal/me.ics".into(),
            pill_downloads: true,
            shortcut: "Alt+Shift+B".into(),
            modules: vec!["clock".into(), "cpu".into()],
            pinned: vec![Pinned {
                name: "Notepad".into(),
                path: "C:\\Windows\\notepad.exe".into(),
            }],
            layout: LAYOUT,
            welcomed: true,
        };
        assert_eq!(BarConfig::from_json(&c.to_json()), c);
    }

    #[test]
    fn config_old_file_keeps_settings_but_gets_the_new_default_modules() {
        let c = BarConfig::from_json(
            "{\"enabled\":true,\"theme\":\"white\",\"modules\":[\"find\",\"chat\",\"cpu\"]}",
        );
        assert!(c.enabled);
        assert_eq!(c.theme, BarTheme::White);
        // A file from before several screens: the main screen only, as it was.
        assert_eq!(c.screens, crate::screens::BarScreens::Main);
        assert_eq!(c.modules, BarConfig::default().modules);
        assert_eq!(c.layout, LAYOUT);
    }

    #[test]
    fn config_pinned_are_checked() {
        let c = BarConfig::from_json(
            "{\"layout\":2,\"pinned\":[{\"name\":\"A\",\"path\":\"C:\\\\a.exe\"},{\"name\":\"dup\",\"path\":\"c:\\\\A.EXE\"},{\"name\":\" \",\"path\":\"C:\\\\b.exe\"},{\"name\":\"C\",\"path\":\"\"}]}",
        );
        assert_eq!(c.pinned.len(), 1);
        assert_eq!(c.pinned[0].name, "A");
    }

    #[test]
    fn config_pinned_are_capped() {
        let many: Vec<String> = (0..40)
            .map(|i| format!("{{\"name\":\"p{i}\",\"path\":\"C:\\\\p{i}.exe\"}}"))
            .collect();
        let c = BarConfig::from_json(&format!("{{\"layout\":2,\"pinned\":[{}]}}", many.join(",")));
        assert_eq!(c.pinned.len(), MAX_PINNED);
    }

    #[test]
    fn zone_edge_strip_and_away() {
        // A 1920 wide monitor at the origin with a 68 px strip.
        let z = |x, y| zone_for(x, y, 0.0, 0.0, 1920.0, 68.0);
        assert_eq!(z(500.0, 0.0), Zone::Edge);
        assert_eq!(z(500.0, 2.0), Zone::Edge);
        assert_eq!(z(500.0, 3.0), Zone::Strip);
        assert_eq!(z(500.0, 68.0), Zone::Strip);
        assert_eq!(z(500.0, 69.0), Zone::Away);
        assert_eq!(z(1920.0, 0.0), Zone::Away); // the next monitor
        assert_eq!(z(-1.0, 0.0), Zone::Away);
        assert_eq!(z(500.0, -5.0), Zone::Away); // a monitor above
    }

    #[test]
    fn full_screen_windows_are_told_from_maximized_ones() {
        let mon = (0, 0, 1920, 1080);
        // A game or a browser in full screen: covers the monitor, no title bar.
        assert!(covers_screen(
            (0, 0, 1920, 1080),
            mon,
            0x9400_0000,
            "Chrome_WidgetWin_1"
        ));
        // A bit larger than the monitor still counts.
        assert!(covers_screen(
            (-8, -8, 1928, 1088),
            mon,
            0x1400_0000,
            "SDL_app"
        ));
        // A maximized window has a title bar, even when it covers everything (taskbar hidden).
        assert!(!covers_screen(
            (-8, -8, 1928, 1040),
            mon,
            0x15CF_0000,
            "CASCADIA_HOSTING_WINDOW_CLASS"
        ));
        // A window that does not cover the monitor.
        assert!(!covers_screen(
            (0, 0, 1280, 720),
            mon,
            0x9400_0000,
            "Notepad"
        ));
        // The desktop and the taskbar are never "full screen".
        assert!(!covers_screen(
            (0, 0, 1920, 1080),
            mon,
            0x9600_0000,
            "Progman"
        ));
        assert!(!covers_screen(
            (0, 0, 1920, 1080),
            mon,
            0x9600_0000,
            "WorkerW"
        ));
    }

    #[test]
    fn notifications_are_on_by_default_and_old_files_are_moved_over_once() {
        assert!(BarConfig::default().system_notifications && BarConfig::default().hide_toasts);
        // A file from before: notifications were off. It is moved over once...
        let old = BarConfig::from_json(r#"{"enabled":true,"systemNotifications":false}"#);
        assert!(old.system_notifications && old.notif_v == 1);
        // ...and when the user turns them off afterwards, that stays.
        let mine =
            BarConfig::from_json(r#"{"enabled":true,"systemNotifications":false,"notifV":1}"#);
        assert!(!mine.system_notifications);
    }

    #[test]
    fn motion_defaults_to_auto_and_is_kept() {
        assert_eq!(BarConfig::default().motion, BarMotion::Auto);
        for (name, want) in [
            ("lively", BarMotion::Lively),
            ("calm", BarMotion::Calm),
            ("off", BarMotion::Off),
            ("auto", BarMotion::Auto),
        ] {
            let c = BarConfig::from_json(&format!("{{\"layout\":2,\"motion\":\"{name}\"}}"));
            assert_eq!(c.motion, want);
        }
        // Something unknown gives the defaults for the whole file, never a crash.
        assert_eq!(
            BarConfig::from_json("{\"layout\":2,\"motion\":\"wild\"}").motion,
            BarMotion::Auto
        );
    }

    #[test]
    fn pins_follow_the_order_the_page_sends() {
        let pin = |n: &str| Pinned {
            name: n.into(),
            path: format!("C:/{n}.exe"),
        };
        let pins = [pin("A"), pin("B"), pin("C")];
        let key = |n: &str| format!("c:/{}.exe", n.to_lowercase());
        let got = reorder_pins(&pins, &[key("C"), key("A"), key("B")]);
        assert_eq!(
            got.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["C", "A", "B"]
        );
        // A pin that is not listed stays, after the listed ones; unknown and repeated keys change nothing.
        let got = reorder_pins(&pins, &[key("C"), "nope".into(), key("C")]);
        assert_eq!(
            got.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["C", "A", "B"]
        );
        assert_eq!(reorder_pins(&pins, &[]), pins.to_vec());
    }

    #[test]
    fn the_boot_guard_trips_on_a_crash_loop_only() {
        // A healthy history: every start wrote 0 again, so each start sees 0 and counts 1.
        assert_eq!(boot_guard(0), (false, 1));
        // One start that died early: the next is still normal.
        assert_eq!(boot_guard(1), (false, 2));
        // Two in a row: safe, and the counter is reset.
        assert_eq!(boot_guard(2), (true, 0));
        assert_eq!(boot_guard(9), (true, 0));
    }

    #[test]
    fn the_start_counter_file_is_forgiving() {
        assert_eq!(parse_starts(&starts_json(2)), 2);
        assert_eq!(parse_starts(""), 0);
        assert_eq!(parse_starts("{\"starts\":\"many\"}"), 0);
        assert_eq!(parse_starts("{\"starts\":99999999}"), 1000);
        assert_eq!(parse_starts("not json"), 0);
    }

    #[test]
    fn pill_zone_is_only_the_time_chip() {
        // A 1920 monitor, a time chip 60 px wide at x 930 (screen centre 960).
        let z = |x, y| pill_zone(x, y, 0.0, 0.0, 930.0, 60.0, 1.0);
        assert_eq!(z(960.0, 0.0), Zone::Edge);
        assert_eq!(z(960.0, 20.0), Zone::Edge);
        assert_eq!(z(928.0, 10.0), Zone::Edge); // the border counts
        assert_eq!(z(960.0, 40.0), Zone::Away); // below the pill
        assert_eq!(z(500.0, 0.0), Zone::Away); // top left of the screen
        assert_eq!(z(1700.0, 0.0), Zone::Away); // top right of the screen
        assert_eq!(z(900.0, 5.0), Zone::Away); // on the pill but not on the time
    }

    #[test]
    fn pill_zone_follows_scale_and_monitor() {
        // 150 % scale: the chip starts at 930 logical = 1395 physical.
        assert_eq!(
            pill_zone(1420.0, 10.0, 0.0, 0.0, 930.0, 60.0, 1.5),
            Zone::Edge
        );
        assert_eq!(
            pill_zone(1300.0, 10.0, 0.0, 0.0, 930.0, 60.0, 1.5),
            Zone::Away
        );
        // A second monitor starting at x 1920.
        assert_eq!(
            pill_zone(1920.0 + 1420.0, 10.0, 1920.0, 0.0, 930.0, 60.0, 1.5),
            Zone::Edge
        );
        assert_eq!(
            pill_zone(1420.0, 10.0, 1920.0, 0.0, 930.0, 60.0, 1.5),
            Zone::Away
        );
    }

    #[test]
    fn config_shortcut_has_a_default_and_is_kept() {
        assert_eq!(BarConfig::default().shortcut, DEFAULT_SHORTCUT);
        assert_eq!(
            BarConfig::from_json("{\"layout\":2,\"shortcut\":\"Alt+Shift+B\"}").shortcut,
            "Alt+Shift+B"
        );
        assert_eq!(
            BarConfig::from_json("{\"layout\":2,\"shortcut\":\"  \"}").shortcut,
            DEFAULT_SHORTCUT
        );
        assert!(BarConfig::default().system_notifications);
    }

    #[test]
    fn zone_follows_the_monitor_origin() {
        assert_eq!(zone_for(2500.0, 1.0, 1920.0, 0.0, 1920.0, 68.0), Zone::Edge);
        assert_eq!(zone_for(100.0, 1.0, 1920.0, 0.0, 1920.0, 68.0), Zone::Away);
    }

    #[test]
    fn resting_on_the_edge_rings_then_opens() {
        let mut d = Dwell::default();
        assert_eq!(d.step(0, Zone::Edge, false), Step::None);
        assert_eq!(d.step(100, Zone::Edge, false), Step::None);
        assert_eq!(d.step(EDGE_DWELL_MS, Zone::Edge, false), Step::Ring);
        assert!(d.is_ringing());
        assert_eq!(d.step(EDGE_DWELL_MS + 300, Zone::Strip, false), Step::None);
        assert_eq!(
            d.step(EDGE_DWELL_MS + RING_MS, Zone::Edge, false),
            Step::Open
        );
        assert!(!d.is_ringing());
    }

    #[test]
    fn leaving_the_edge_early_starts_nothing() {
        let mut d = Dwell::default();
        d.step(0, Zone::Edge, false);
        // Moved down before the dwell ended: no ring ever starts.
        assert_eq!(d.step(100, Zone::Strip, false), Step::None);
        assert_eq!(d.step(5000, Zone::Strip, false), Step::None);
        assert!(!d.is_ringing());
    }

    #[test]
    fn leaving_during_the_ring_cancels_it() {
        let mut d = Dwell::default();
        d.step(0, Zone::Edge, false);
        assert_eq!(d.step(EDGE_DWELL_MS, Zone::Edge, false), Step::Ring);
        assert_eq!(
            d.step(EDGE_DWELL_MS + 200, Zone::Away, false),
            Step::CancelRing
        );
        // Back to idle: the same pointer on the edge starts over.
        assert_eq!(d.step(EDGE_DWELL_MS + 300, Zone::Edge, false), Step::None);
        assert_eq!(
            d.step(EDGE_DWELL_MS + 300 + EDGE_DWELL_MS, Zone::Edge, false),
            Step::Ring
        );
    }

    #[test]
    fn a_held_mouse_button_blocks_opening() {
        let mut d = Dwell::default();
        d.step(0, Zone::Edge, true);
        assert_eq!(d.step(1000, Zone::Edge, true), Step::None);
        assert!(!d.is_ringing());
        // Pressing during a ring cancels it.
        let mut d = Dwell::default();
        d.step(0, Zone::Edge, false);
        d.step(EDGE_DWELL_MS, Zone::Edge, false);
        assert_eq!(
            d.step(EDGE_DWELL_MS + 50, Zone::Edge, true),
            Step::CancelRing
        );
    }

    fn opened() -> Dwell {
        let mut d = Dwell::default();
        d.step(0, Zone::Edge, false);
        d.step(EDGE_DWELL_MS, Zone::Edge, false);
        assert_eq!(
            d.step(EDGE_DWELL_MS + RING_MS, Zone::Edge, false),
            Step::Open
        );
        d
    }

    #[test]
    fn open_bar_closes_after_the_grace() {
        let mut d = opened();
        let t = 2000;
        assert_eq!(d.step(t, Zone::Away, false), Step::None);
        assert_eq!(
            d.step(t + LEAVE_GRACE_MS - 1, Zone::Away, false),
            Step::None
        );
        assert_eq!(d.step(t + LEAVE_GRACE_MS, Zone::Away, false), Step::Close);
    }

    #[test]
    fn coming_back_within_the_grace_keeps_it_open() {
        let mut d = opened();
        d.step(2000, Zone::Away, false);
        assert_eq!(d.step(2300, Zone::Strip, false), Step::None);
        // The grace starts over on the next departure.
        assert_eq!(d.step(5000, Zone::Away, false), Step::None);
        assert_eq!(
            d.step(5000 + LEAVE_GRACE_MS, Zone::Away, false),
            Step::Close
        );
    }

    #[test]
    fn a_button_held_inside_the_open_bar_does_not_close_it() {
        let mut d = opened();
        assert_eq!(d.step(2000, Zone::Strip, true), Step::None);
        assert_eq!(d.step(9000, Zone::Strip, true), Step::None);
    }

    #[test]
    fn island_bounds_are_centred_and_capped() {
        // 600 logical px island at 100 %: 624 wide, centred on the pointer at the middle of a 1920 monitor.
        assert_eq!(
            island_bounds(0.0, 1920.0, 600.0, 1.0, 960.0),
            (648.0, 624.0)
        );
        // 150 % scale scales the margins too.
        assert_eq!(
            island_bounds(0.0, 1920.0, 600.0, 1.5, 960.0),
            (492.0, 936.0)
        );
        // A pointer near either edge keeps the bar on the monitor.
        assert_eq!(island_bounds(0.0, 1920.0, 600.0, 1.0, 10.0), (0.0, 624.0));
        assert_eq!(
            island_bounds(0.0, 1920.0, 600.0, 1.0, 1915.0),
            (1296.0, 624.0)
        );
        // A monitor not at the origin.
        assert_eq!(
            island_bounds(1920.0, 1920.0, 600.0, 1.0, 2880.0),
            (2568.0, 624.0)
        );
        // Wider than the monitor: capped at the monitor.
        assert_eq!(island_bounds(0.0, 500.0, 900.0, 1.0, 250.0), (0.0, 500.0));
    }

    #[test]
    fn open_state_is_reported() {
        let mut d = opened();
        assert!(d.is_open());
        d.step(2000, Zone::Away, false);
        assert!(d.is_open());
        d.step(2000 + LEAVE_GRACE_MS, Zone::Away, false);
        assert!(!d.is_open());
    }

    #[test]
    fn a_click_opens_at_once_and_only_once() {
        let mut d = Dwell::default();
        assert_eq!(d.force_open(), Step::Open);
        assert!(d.is_open());
        assert_eq!(d.force_open(), Step::None);
        // Also from the middle of a ring.
        let mut d = Dwell::default();
        d.step(0, Zone::Edge, false);
        d.step(EDGE_DWELL_MS, Zone::Edge, false);
        assert!(d.is_ringing());
        assert_eq!(d.force_open(), Step::Open);
        assert!(!d.is_ringing());
    }

    #[test]
    fn reset_returns_to_hidden() {
        let mut d = opened();
        d.reset();
        assert_eq!(d.step(10, Zone::Strip, false), Step::None);
        assert!(!d.is_ringing());
    }

    #[test]
    fn fluid_settings_default_to_classic_and_are_clamped() {
        let d = BarConfig::default();
        assert!(
            d.win_key && d.volume_keys,
            "the keys follow the bar by default"
        );
        assert_eq!(d.island, IslandStyle::Classic);
        assert!(!d.open_on_hover);
        assert_eq!(d.fold_ms, DEFAULT_FOLD_MS);
        let c = BarConfig::from_json(r#"{"island":"fluid","openOnHover":true,"foldMs":5}"#);
        assert_eq!(c.island, IslandStyle::Fluid);
        assert!(c.open_on_hover);
        assert_eq!(c.fold_ms, MIN_FOLD_MS);
        assert_eq!(
            BarConfig::from_json(r#"{"foldMs":999999}"#).fold_ms,
            MAX_FOLD_MS
        );
        // A file from before Fluid existed keeps Classic.
        assert_eq!(
            BarConfig::from_json(r#"{"enabled":true}"#).island,
            IslandStyle::Classic
        );
    }
}
