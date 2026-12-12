//! What the compact pill shows in its right-hand slot besides the time: the next calendar event, a download in progress, or the
//! timer, and which one wins. Pure logic, no Windows calls.

/// One calendar event: when it starts (seconds since 1970, UTC) and its title.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub start: i64,
    pub title: String,
}

/// Seconds since 1970 (UTC) for a calendar date and time; the same civil-date algorithm as `days_from_civil`.
pub fn epoch_from_civil(y: i64, m: i64, d: i64, hh: i64, mm: i64, ss: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) * 86_400 + hh * 3600 + mm * 60 + ss
}

/// `20261118T143000Z` (UTC), `20261118T143000` (local, taken as `tz_offset` seconds east of UTC). An all-day date or anything
/// else gives None.
fn parse_when(v: &str, tz_offset: i64) -> Option<i64> {
    let v = v.trim();
    let (body, utc) = match v.strip_suffix('Z') {
        Some(b) => (b, true),
        None => (v, false),
    };
    let (date, time) = body.split_once('T')?;
    if date.len() != 8
        || time.len() < 6
        || !date.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let n = |s: &str| s.parse::<i64>().ok();
    let secs = epoch_from_civil(
        n(&date[0..4])?,
        n(&date[4..6])?,
        n(&date[6..8])?,
        n(&time[0..2])?,
        n(&time[2..4])?,
        n(&time[4..6])?,
    );
    Some(if utc { secs } else { secs - tz_offset })
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => out.push(' '),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out.trim().to_string()
}

/// The events of an iCalendar (`.ics`) text, in file order. Cancelled events, all-day events and events without a title are left
/// out. Repeating events count only at the date of their first occurrence (`RRULE` is not expanded), and a time zone name is not
/// looked up: a time with a `TZID` is read as local time.
pub fn parse_ics(text: &str, tz_offset: i64) -> Vec<Event> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        if let Some(rest) = raw.strip_prefix([' ', '\t']) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(raw.to_string());
    }
    let mut out = Vec::new();
    let (mut inside, mut start, mut title, mut cancelled) = (false, None, String::new(), false);
    for l in &lines {
        let (key, value) = match l.split_once(':') {
            Some(kv) => kv,
            None => continue,
        };
        let name = key.split(';').next().unwrap_or("").to_ascii_uppercase();
        match (name.as_str(), value) {
            ("BEGIN", v) if v.eq_ignore_ascii_case("VEVENT") => {
                (inside, start, title, cancelled) = (true, None, String::new(), false);
            }
            ("END", v) if v.eq_ignore_ascii_case("VEVENT") => {
                if let (true, Some(s), false) = (inside, start, cancelled) {
                    if !title.is_empty() {
                        out.push(Event {
                            start: s,
                            title: title.clone(),
                        });
                    }
                }
                inside = false;
            }
            ("DTSTART", v) if inside => start = parse_when(v, tz_offset),
            ("SUMMARY", v) if inside => title = unescape(v),
            ("STATUS", v) if inside => cancelled = v.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    out
}

/// The first event that starts within `within` seconds from `now` (one that started up to a minute ago still counts).
pub fn next_event(events: &[Event], now: i64, within: i64) -> Option<&Event> {
    events
        .iter()
        .filter(|e| e.start >= now - 60 && e.start <= now + within)
        .min_by_key(|e| e.start)
}

/// "Standup · 12 min", "Standup · now", the title cut to fit.
pub fn event_text(title: &str, secs_until: i64) -> String {
    let t: String = if title.chars().count() > 22 {
        title.chars().take(21).collect::<String>() + "…"
    } else {
        title.to_string()
    };
    let when = match secs_until {
        s if s <= 60 => "now".to_string(),
        s if s < 3600 => format!("{} min", (s + 59) / 60),
        s => format!("{} h {} min", s / 3600, (s % 3600 + 59) / 60),
    };
    format!("{t} · {when}")
}

/// An event this close takes the slot even from a running timer.
pub const IMMINENT_SECS: i64 = 120;
/// Events further away than this are not shown.
pub const EVENT_WINDOW_SECS: i64 = 15 * 60;

/// What the slot shows, most important first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// An event about to start.
    Imminent,
    Timer,
    /// An event within the window.
    Event,
    Download,
    Clock,
}

impl Slot {
    fn rank(self) -> u8 {
        self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            Slot::Imminent | Slot::Event => "event",
            Slot::Timer => "timer",
            Slot::Download => "download",
            Slot::Clock => "clock",
        }
    }
}

/// The best slot for what is going on now. `event_in` is the seconds until the next event inside the window, if any.
pub fn pick(timer: bool, event_in: Option<i64>, download: bool) -> Slot {
    match event_in {
        Some(s) if s <= IMMINENT_SECS => Slot::Imminent,
        _ if timer => Slot::Timer,
        Some(_) => Slot::Event,
        None if download => Slot::Download,
        None => Slot::Clock,
    }
}

/// Keeps the slot from flickering: something more important takes over at once, but a slot is only given up for a less important
/// one when that has been wanted for `DROP_MS` and the current one has been shown for `SHOW_MS`.
#[derive(Debug, Clone)]
pub struct Hold {
    current: Slot,
    since: u64,
    worse_since: Option<u64>,
}

pub const DROP_MS: u64 = 3000;
pub const SHOW_MS: u64 = 4000;

impl Hold {
    pub fn new() -> Hold {
        Hold {
            current: Slot::Clock,
            since: 0,
            worse_since: None,
        }
    }

    pub fn update(&mut self, now_ms: u64, wanted: Slot) -> Slot {
        if wanted == self.current {
            self.worse_since = None;
        } else if wanted.rank() < self.current.rank() {
            self.current = wanted;
            self.since = now_ms;
            self.worse_since = None;
        } else {
            let w = *self.worse_since.get_or_insert(now_ms);
            if now_ms.saturating_sub(w) >= DROP_MS && now_ms.saturating_sub(self.since) >= SHOW_MS {
                self.current = wanted;
                self.since = now_ms;
                self.worse_since = None;
            }
        }
        self.current
    }
}

impl Default for Hold {
    fn default() -> Self {
        Hold::new()
    }
}

/// A file name that a browser is still downloading into.
pub fn is_partial_download(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        ".crdownload",
        ".part",
        ".download",
        ".opdownload",
        ".partial",
    ]
    .iter()
    .any(|e| n.ends_with(e))
}

/// The name shown for a partial download: the real file name without the temporary ending.
pub fn download_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for e in [
        ".crdownload",
        ".part",
        ".download",
        ".opdownload",
        ".partial",
    ] {
        if lower.ends_with(e) {
            return name[..name.len() - e.len()].to_string();
        }
    }
    name.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICS: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20261118T143000Z\r\nSUMMARY:Standup\\, daily\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nDTSTART;TZID=Europe/Paris:20261118T090000\r\nSUMMARY:Local\r\n a long folded title\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261118\r\nSUMMARY:All day\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nDTSTART:20261118T150000Z\r\nSUMMARY:Gone\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nDTSTART:20261118T160000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn civil_dates_become_epoch_seconds() {
        assert_eq!(epoch_from_civil(1970, 1, 1, 0, 0, 0), 0);
        assert_eq!(epoch_from_civil(2000, 3, 1, 0, 0, 0), 951_868_800);
        assert_eq!(epoch_from_civil(2026, 11, 18, 14, 30, 0), 1_795_012_200);
    }

    #[test]
    fn the_calendar_file_is_read_forgivingly() {
        let ev = parse_ics(ICS, 3600);
        assert_eq!(
            ev.len(),
            2,
            "all-day, cancelled and untitled events are left out"
        );
        assert_eq!(ev[0].title, "Standup, daily");
        assert_eq!(ev[0].start, 1_795_012_200);
        // A time without Z is local: one hour east of UTC means 09:00 local is 08:00 UTC.
        assert_eq!(ev[1].title, "Locala long folded title");
        assert_eq!(ev[1].start, epoch_from_civil(2026, 11, 18, 8, 0, 0));
        assert!(parse_ics("garbage", 0).is_empty());
        assert!(parse_ics("", 0).is_empty());
    }

    #[test]
    fn the_next_event_is_the_first_inside_the_window() {
        let ev = parse_ics(ICS, 0);
        let at = |h, m| epoch_from_civil(2026, 11, 18, h, m, 0);
        assert_eq!(
            next_event(&ev, at(14, 20), EVENT_WINDOW_SECS).map(|e| e.title.as_str()),
            Some("Standup, daily")
        );
        assert!(
            next_event(&ev, at(14, 0), EVENT_WINDOW_SECS).is_none(),
            "30 minutes away is outside a 15 minute window"
        );
        assert!(
            next_event(&ev, at(14, 40), EVENT_WINDOW_SECS).is_none(),
            "10 minutes after the start is over"
        );
        assert!(
            next_event(&ev, at(14, 30) + 30, EVENT_WINDOW_SECS).is_some(),
            "a few seconds in still counts"
        );
    }

    #[test]
    fn event_text_reads_naturally() {
        assert_eq!(event_text("Standup", 12 * 60), "Standup · 12 min");
        assert_eq!(event_text("Standup", 30), "Standup · now");
        assert_eq!(event_text("Standup", 61), "Standup · 2 min");
        assert_eq!(
            event_text("A very long meeting title indeed", 300),
            "A very long meeting t… · 5 min"
        );
        assert_eq!(event_text("Trip", 3 * 3600 + 20 * 60), "Trip · 3 h 20 min");
    }

    #[test]
    fn the_most_important_thing_gets_the_slot() {
        assert_eq!(pick(false, None, false), Slot::Clock);
        assert_eq!(pick(false, None, true), Slot::Download);
        assert_eq!(
            pick(false, Some(600), true),
            Slot::Event,
            "an event beats a download"
        );
        assert_eq!(
            pick(true, Some(600), true),
            Slot::Timer,
            "the user's timer beats an event further off"
        );
        assert_eq!(
            pick(true, Some(90), false),
            Slot::Imminent,
            "an event about to start beats the timer"
        );
        assert_eq!(pick(true, None, true), Slot::Timer);
    }

    #[test]
    fn the_slot_does_not_flicker() {
        // Clock is the least important, so a download is more important: it takes over at once.
        let mut h = Hold::new();
        h.update(0, Slot::Clock);
        assert_eq!(h.update(100, Slot::Download), Slot::Download);
        // The download flaps away for a moment (a temporary file renamed): the slot stays.
        assert_eq!(h.update(1000, Slot::Clock), Slot::Download);
        assert_eq!(h.update(2000, Slot::Download), Slot::Download);
        // Gone for good: given up only after 3 s of wanting the clock and 4 s shown.
        assert_eq!(h.update(3000, Slot::Clock), Slot::Download);
        assert_eq!(h.update(5900, Slot::Clock), Slot::Download);
        assert_eq!(h.update(6100, Slot::Clock), Slot::Clock);
        // Something more important takes over immediately.
        assert_eq!(h.update(6200, Slot::Imminent), Slot::Imminent);
    }

    #[test]
    fn partial_downloads_are_recognised() {
        assert!(is_partial_download("movie.mp4.crdownload"));
        assert!(is_partial_download("ISO.PART"));
        assert!(!is_partial_download("notes.txt"));
        assert_eq!(download_name("movie.mp4.crdownload"), "movie.mp4");
        assert_eq!(download_name("plain.txt"), "plain.txt");
    }
}
