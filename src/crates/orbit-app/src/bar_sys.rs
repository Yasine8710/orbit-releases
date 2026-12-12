//! The Orbit Bar's background work: it watches the open windows, the volume, Wi-Fi, Bluetooth, battery, what is playing, the clipboard
//! and a few quick settings, and sends the page only what changed. It also tells the page when something happened (a battery event, a
//! Windows notification), carries out the clicks the page reports, and keeps the Windows taskbar hidden while the bar replaces it
//! (with the old setting written down first, so it can always be given back).
use crate::Ev;
use base64::Engine;
use orbit_core::bar::Pinned;
use orbit_core::bar_items::{
    build_apps, AppItem, BatteryEvent, BatteryWatch, ClipHistory, WinInfo,
};
use orbit_core::launch::{Launch, Seen};
use orbit_core::pill;
use orbit_win::{clipboard, media, net, notify, shell, sysbar, thumbs, wins};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;

/// What the thread needs to know from the settings.
#[derive(Default, Clone)]
pub struct SysCfg {
    pub pinned: Vec<Pinned>,
    pub modules: Vec<String>,
    pub clip_on: bool,
    /// Show Windows notifications on the island.
    pub notifications: bool,
    /// Windows' own pop-ups are switched off while the island shows notifications.
    pub hide_toasts: bool,
    /// The folder Orbit keeps its files in (where the saved notification setting goes).
    pub dir: std::path::PathBuf,
    /// The pill shows the next event of the calendar file, and downloads in progress.
    pub pill_events: bool,
    pub pill_calendar: String,
    pub pill_downloads: bool,
}

pub struct Sys {
    cfg: Mutex<SysCfg>,
    clip: Mutex<ClipHistory>,
    apps: Mutex<Vec<AppItem>>,
    resend: AtomicBool,
    proxy: Mutex<Option<EventLoopProxy<Ev>>>,
    notice_id: AtomicU64,
    /// A timer is running in the page (the pill's slot is decided here, so Rust has to know).
    timer_on: AtomicBool,
    /// Do not disturb: notifications are not shown on the island (and are still kept by Windows).
    muted: AtomicBool,
    /// Windows' own pop-ups are switched off right now (set by the thread).
    hidden: AtomicBool,
    /// The apps listed in Orbit's Start: only these ids may be started from the page.
    start_ids: Mutex<HashSet<String>>,
    start_busy: AtomicBool,
    start_at: Mutex<Option<Instant>>,
    /// An app started from the bar whose first window has not shown yet (the island shows it opening).
    launch: Mutex<Option<(Launch, Instant)>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Sys {
    pub fn new() -> Arc<Sys> {
        Arc::new(Sys {
            cfg: Mutex::new(SysCfg::default()),
            clip: Mutex::new(ClipHistory::default()),
            apps: Mutex::new(Vec::new()),
            resend: AtomicBool::new(true),
            proxy: Mutex::new(None),
            notice_id: AtomicU64::new(0),
            timer_on: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            hidden: AtomicBool::new(false),
            start_ids: Mutex::new(HashSet::new()),
            start_busy: AtomicBool::new(false),
            start_at: Mutex::new(None),
            launch: Mutex::new(None),
        })
    }

    /// Reads the apps Windows lists in Start on a thread of its own and sends them to the page (`startApps`): the names first, then
    /// again with their icons (an icon takes the Shell a while). Read again at most every five minutes.
    pub fn refresh_start_apps(self: &Arc<Self>) {
        if lock(&self.start_at).is_some_and(|t| t.elapsed() < Duration::from_secs(300)) {
            return;
        }
        if self.start_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let apps = orbit_win::startapps::list();
            *lock(&me.start_ids) = apps.iter().map(|a| a.id.clone()).collect();
            let send = |list: Vec<Value>| {
                if let Some(p) = lock(&me.proxy).as_ref() {
                    let _ = p.send_event(Ev::BarSys(json!({ "startApps": list })));
                }
            };
            send(
                apps.iter()
                    .map(|a| json!({"name": a.name, "id": a.id}))
                    .collect(),
            );
            send(
                apps.iter()
                    .map(|a| json!({"name": a.name, "id": a.id, "icon": icon_url(&format!(r"shell:AppsFolder\{}", a.id))}))
                    .collect(),
            );
            *lock(&me.start_at) = Some(Instant::now());
            me.start_busy.store(false, Ordering::SeqCst);
        });
    }

    /// Starts an app from Orbit's Start. Only an id from the list read from Windows is accepted.
    pub fn start_app(&self, id: &str) -> bool {
        if !lock(&self.start_ids).contains(id) {
            return false;
        }
        self.begin_launch();
        self.launched(shell::open_path(Path::new(&format!(
            r"shell:AppsFolder\{id}"
        ))))
    }

    /// Call just before starting an app, so the windows already open are known.
    fn begin_launch(&self) {
        let open: Vec<i64> = wins::list().iter().map(|w| w.hwnd as i64).collect();
        let front = wins::foreground() as i64;
        *lock(&self.launch) = Some((Launch::new(&open, front, 0), Instant::now()));
    }

    /// Windows refused to start it: the island says so instead of waiting for a window.
    fn launched(&self, ok: bool) -> bool {
        if !ok {
            *lock(&self.launch) = None;
            self.tell(json!({ "launch": "failed" }));
        }
        ok
    }

    fn tell(&self, v: Value) {
        if let Some(p) = lock(&self.proxy).as_ref() {
            let _ = p.send_event(Ev::BarSys(v));
        }
    }

    /// New settings: the pinned programs, the modules shown, the clipboard switch. Switching the history off forgets it.
    pub fn set_cfg(&self, cfg: SysCfg) {
        if !cfg.clip_on {
            lock(&self.clip).clear_all();
        }
        *lock(&self.cfg) = cfg;
        self.resend();
    }

    /// Have the next round send everything again (the page was reloaded or the settings changed).
    pub fn resend(&self) {
        self.resend.store(true, Ordering::SeqCst);
    }

    /// Flips do not disturb and returns the new state.
    pub fn toggle_muted(&self) -> bool {
        !self.muted.fetch_xor(true, Ordering::SeqCst)
    }

    pub fn toasts_hidden(&self) -> bool {
        self.hidden.load(Ordering::SeqCst)
    }

    pub fn set_timer(&self, on: bool) {
        self.timer_on.store(on, Ordering::SeqCst);
    }

    pub fn apps(&self) -> Vec<AppItem> {
        lock(&self.apps).clone()
    }

    pub fn clip_text(&self, id: u64) -> Option<String> {
        lock(&self.clip).text_of(id).map(str::to_string)
    }

    pub fn clip_pin(&self, id: u64) {
        lock(&self.clip).toggle_pin(id);
        self.resend();
    }

    pub fn clip_clear(&self) {
        lock(&self.clip).clear();
        self.resend();
    }

    /// Tells the page something happened: it appears on the island. `kind` picks the icon and the look (`battery`, `toast`, `info`).
    pub fn notice(&self, kind: &str, app: &str, title: &str, body: &str) {
        self.notice_with(kind, app, title, body, None, None);
    }

    /// Like `notice`; `tid` is the Windows notification it shows, so the page can offer Open and Dismiss for it.
    pub fn notice_with(
        &self,
        kind: &str,
        app: &str,
        title: &str,
        body: &str,
        tid: Option<u32>,
        logo: Option<&str>,
    ) {
        let id = self.notice_id.fetch_add(1, Ordering::SeqCst) + 1;
        let v = json!({"notice": {"id": id, "kind": kind, "app": app, "title": title, "body": body, "tid": tid, "logo": logo}});
        if let Some(p) = lock(&self.proxy).as_ref() {
            let _ = p.send_event(Ev::BarSys(v));
        }
    }

    /// Looks up the Wi-Fi networks in range, the radios and the paired Bluetooth devices and sends them to the page. Runs on its own
    /// thread: asking Windows can take a second.
    pub fn net_refresh(self: &Arc<Self>) {
        let this = self.clone();
        std::thread::spawn(move || {
            let radios = net::radios();
            let nets: Vec<Value> = net::networks()
                .into_iter()
                .take(12)
                .map(|n| json!({"ssid": n.ssid, "signal": n.signal, "secured": n.secured, "connected": n.connected, "known": n.known}))
                .collect();
            let bt: Vec<Value> = net::bluetooth_devices()
                .into_iter()
                .take(12)
                .map(|d| json!({"name": d.name, "connected": d.connected}))
                .collect();
            let v = json!({"net": {"wifi": radios.wifi, "bluetooth": radios.bluetooth, "networks": nets, "devices": bt}});
            if let Some(p) = lock(&this.proxy).as_ref() {
                let _ = p.send_event(Ev::BarSys(v));
            }
        });
    }

    /// Turns a radio on or off, then refreshes what the panel shows.
    pub fn set_radio(self: &Arc<Self>, kind: &str, on: bool) {
        let this = self.clone();
        let kind = kind.to_string();
        std::thread::spawn(move || {
            if !net::set_radio(&kind, on) {
                this.notice(
                    "info",
                    "Orbit",
                    "Windows did not allow that",
                    "Allow Orbit to control radios in Windows Settings, Privacy.",
                );
            }
            std::thread::sleep(Duration::from_millis(900));
            this.net_refresh();
        });
    }

    /// Joins a Wi-Fi network Windows already has a saved profile for.
    pub fn wifi_connect(self: &Arc<Self>, ssid: &str) {
        let this = self.clone();
        let ssid = ssid.to_string();
        std::thread::spawn(move || {
            if !net::connect(&ssid) {
                this.notice(
                    "info",
                    "Wi-Fi",
                    "Could not connect",
                    "Open the Wi-Fi settings to join this network.",
                );
            }
            std::thread::sleep(Duration::from_millis(2500));
            this.net_refresh();
        });
    }

    /// A click on a taskbar icon: start a pinned program that is not running, otherwise bring its window forward, or minimize it when
    /// it already has the keyboard (with several windows, go to the next one).
    pub fn app_click(&self, key: &str) {
        let items = self.apps();
        let Some(it) = items.iter().find(|i| i.key == key) else {
            return;
        };
        if it.windows.is_empty() {
            // Only a program or a shortcut that exists is started, never a script or a folder.
            let p = Path::new(&it.exe);
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase());
            if p.is_file() && matches!(ext.as_deref(), Some("exe") | Some("lnk")) {
                self.begin_launch();
                self.launched(shell::open_path(p));
            }
            return;
        }
        let fg = wins::foreground() as i64;
        match it.windows.iter().position(|w| *w == fg) {
            Some(_) if it.windows.len() == 1 => wins::minimize(fg as isize),
            Some(at) => {
                wins::activate(it.windows[(at + 1) % it.windows.len()] as isize);
            }
            None => {
                wins::activate(it.windows[0] as isize);
            }
        }
    }

    /// Open or dismiss a Windows notification the island showed. The notification is looked up again by its id, so the page never
    /// names what gets started: only a notification Windows still lists can be acted on.
    pub fn toast_act(&self, act: &str, tid: u32) {
        let Some(t) = notify::current(|_| false).into_iter().find(|t| t.id == tid) else {
            return;
        };
        if act == "open" && !t.aumid.is_empty() {
            shell::open_path(Path::new(&format!(r"shell:AppsFolder\{}", t.aumid)));
        }
        notify::dismiss(tid);
    }

    /// Brings one window forward. Only a window that is in the apps list is touched, whatever the page sends.
    pub fn app_window(&self, hwnd: i64) {
        if self.apps().iter().any(|i| i.windows.contains(&hwnd)) {
            wins::activate(hwnd as isize);
        }
    }

    /// A middle click: close the window of that program that has the keyboard, or its first one.
    pub fn app_middle(&self, key: &str) {
        let items = self.apps();
        let Some(it) = items.iter().find(|i| i.key == key) else {
            return;
        };
        let fg = wins::foreground() as i64;
        let target = if it.windows.contains(&fg) {
            Some(fg)
        } else {
            it.windows.first().copied()
        };
        if let Some(h) = target {
            wins::close(h as isize);
        }
    }
}

/// A short list of `key`/`value` pairs sent to the page only when a value differs from the last one sent.
struct Out<'a> {
    map: Map<String, Value>,
    last: &'a mut HashMap<&'static str, Value>,
    force: bool,
}

impl Out<'_> {
    fn put(&mut self, key: &'static str, v: Value) {
        if self.force || self.last.get(key) != Some(&v) {
            self.last.insert(key, v.clone());
            self.map.insert(key.to_string(), v);
        }
    }
}

fn due(t: &mut Instant, every_ms: u64) -> bool {
    if t.elapsed() >= Duration::from_millis(every_ms) {
        *t = Instant::now();
        true
    } else {
        false
    }
}

fn long_ago() -> Instant {
    Instant::now()
        .checked_sub(Duration::from_secs(60))
        .unwrap_or_else(Instant::now)
}

fn icon_url(exe: &str) -> Option<String> {
    let png = thumbs::thumbnail_png(Path::new(exe), 32, thumbs::Mode::IconOnly)?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    ))
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Seconds east of UTC for the user's time zone now, to the quarter hour.
fn tz_offset_secs() -> i64 {
    let (y, mo, d, h, mi, s) = orbit_win::time::local_now();
    let local =
        pill::epoch_from_civil(y as i64, mo as i64, d as i64, h as i64, mi as i64, s as i64);
    ((local - unix_now()) as f64 / 900.0).round() as i64 * 900
}

/// The events of the calendar file at `path` (a `.ics` file up to 5 MB); nothing when it is not set, missing or too big.
fn load_calendar(path: &str) -> Vec<pill::Event> {
    let p = Path::new(path);
    let ok = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ics"))
        && std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() <= 5_000_000);
    if !ok {
        return Vec::new();
    }
    std::fs::read_to_string(p)
        .map(|t| pill::parse_ics(&t, tz_offset_secs()))
        .unwrap_or_default()
}

/// The newest download a browser is still writing (a temporary file changed in the last 20 seconds) in the Downloads folder.
fn latest_download() -> Option<String> {
    let dir = Path::new(&std::env::var_os("USERPROFILE")?).join("Downloads");
    let now = std::time::SystemTime::now();
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !pill::is_partial_download(&name) {
                return None;
            }
            let age = now
                .duration_since(e.metadata().ok()?.modified().ok()?)
                .ok()?;
            (age < Duration::from_secs(20)).then(|| (age, pill::download_name(&name)))
        })
        .min_by_key(|(age, _)| *age)
        .map(|(_, n)| {
            if n.chars().count() > 24 {
                n.chars().take(23).collect::<String>() + "…"
            } else {
                n
            }
        })
}

/// Starts the thread. It works only while `on` is true.
pub fn spawn(sys: Arc<Sys>, on: Arc<AtomicBool>, proxy: EventLoopProxy<Ev>) {
    *lock(&sys.proxy) = Some(proxy.clone());
    std::thread::spawn(move || {
        let mut last: HashMap<&'static str, Value> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        let mut media_key: Option<String> = None;
        let mut icons: HashMap<String, Option<String>> = HashMap::new();
        let (
            mut t_apps,
            mut t_vol,
            mut t_wifi,
            mut t_bat,
            mut t_media,
            mut t_tog,
            mut t_clip,
            mut t_toast,
            mut t_pill,
            mut t_launch,
        ) = (
            long_ago(),
            long_ago(),
            long_ago(),
            long_ago(),
            long_ago(),
            long_ago(),
            long_ago(),
            long_ago(),
            long_ago(),
            long_ago(),
        );
        let mut clip_seq = clipboard::sequence();
        let mut clip_changed = false;
        let mut watch = BatteryWatch::default();
        // Notification ids already seen. The first look only records them, so old notifications do not all pop up at once.
        let mut seen_toasts: Option<HashSet<u32>> = None;
        let mut toast_access: Option<notify::Access> = None;
        // The pill's right-hand slot: calendar events from a file, downloads in a folder, the timer, and which one wins.
        let started = Instant::now();
        let mut hold = pill::Hold::new();
        let (mut events, mut events_path, mut t_events, mut t_dl) = (
            Vec::<pill::Event>::new(),
            String::new(),
            long_ago(),
            long_ago(),
        );
        let mut download: Option<String> = None;
        // Notification logos by app, and whether Windows' own pop-ups are off at the moment.
        let mut logos: HashMap<String, Option<String>> = HashMap::new();
        let mut toasts_hidden = false;
        // The notifications in Windows' list now (id, app), and the ones whose app the user has since brought forward.
        let mut toast_list: Vec<(u32, String)> = Vec::new();
        let mut acked: HashSet<u32> = HashSet::new();
        loop {
            if !on.load(Ordering::SeqCst) {
                if toasts_hidden {
                    toasts_hidden = false;
                    sync_toasts(&lock(&sys.cfg).dir, false);
                }
                sys.resend();
                std::thread::sleep(Duration::from_millis(400));
                continue;
            }
            std::thread::sleep(Duration::from_millis(150));
            let cfg = lock(&sys.cfg).clone();
            let has = |m: &str| cfg.modules.iter().any(|x| x == m);
            let force = sys.resend.swap(false, Ordering::SeqCst);
            if force {
                t_apps = long_ago();
                t_vol = long_ago();
                t_wifi = long_ago();
                t_bat = long_ago();
                t_media = long_ago();
                t_tog = long_ago();
                clip_changed = true;
            }
            if due(&mut t_launch, 300) {
                let mut l = lock(&sys.launch);
                if let Some((tr, at)) = l.as_ref() {
                    let open: Vec<i64> = wins::list().iter().map(|w| w.hwnd as i64).collect();
                    let front = wins::foreground() as i64;
                    let seen = tr.step(&open, front, at.elapsed().as_millis() as u64);
                    if seen != Seen::Waiting {
                        *l = None;
                        drop(l);
                        let state = if seen == Seen::Opened {
                            "opened"
                        } else {
                            "timeout"
                        };
                        sys.tell(json!({ "launch": state }));
                    }
                }
            }
            let mut out = Out {
                map: Map::new(),
                last: &mut last,
                force,
            };

            if has("apps") && due(&mut t_apps, 600) {
                let infos: Vec<WinInfo> = wins::list()
                    .into_iter()
                    .map(|w| WinInfo {
                        hwnd: w.hwnd as i64,
                        title: w.title,
                        exe: w.exe,
                    })
                    .collect();
                let items = build_apps(&cfg.pinned, &infos, wins::foreground() as i64, &mut order);
                // Unread notifications per app: bringing an app forward counts as having seen what it sent.
                for it in items.iter().filter(|i| i.active) {
                    for (id, from) in &toast_list {
                        if orbit_core::bar_items::same_app(&it.name, from) {
                            acked.insert(*id);
                        }
                    }
                }
                let pairs: Vec<(String, String)> = items
                    .iter()
                    .map(|i| (i.key.clone(), i.name.clone()))
                    .collect();
                let unread = orbit_core::bar_items::unread_counts(&pairs, &toast_list, &acked);
                let mut list = Vec::new();
                for it in &items {
                    let key = it.exe.to_lowercase();
                    if !key.is_empty() && !icons.contains_key(&key) {
                        icons.insert(key.clone(), icon_url(&it.exe));
                    }
                    let mut v = serde_json::to_value(it).unwrap_or(Value::Null);
                    if let Some(o) = v.as_object_mut() {
                        o.remove("exe");
                        o.remove("windows");
                        o.remove("titles");
                        o.insert("canPin".into(), json!(!it.exe.is_empty()));
                        o.insert("count".into(), json!(it.windows.len()));
                        o.insert(
                            "unread".into(),
                            json!(unread.get(&it.key).copied().unwrap_or(0)),
                        );
                        // Each window with its title, for the hover preview.
                        o.insert(
                            "wins".into(),
                            Value::Array(
                                it.windows
                                    .iter()
                                    .zip(&it.titles)
                                    .map(|(h, t)| json!({"h": h, "t": t}))
                                    .collect(),
                            ),
                        );
                        o.insert(
                            "icon".into(),
                            icons
                                .get(&key)
                                .cloned()
                                .flatten()
                                .map(Value::from)
                                .unwrap_or(Value::Null),
                        );
                    }
                    list.push(v);
                }
                *lock(&sys.apps) = items;
                out.put("apps", Value::Array(list));
            }
            if (has("volume") || has("toggles")) && due(&mut t_vol, 1000) {
                out.put(
                    "volume",
                    sysbar::volume()
                        .map(|v| json!({"level": v.level, "muted": v.muted}))
                        .unwrap_or(Value::Null),
                );
            }
            if (has("wifi") || has("bluetooth")) && due(&mut t_wifi, 5000) {
                out.put(
                    "wifi",
                    sysbar::wifi()
                        .map(|w| json!({"ssid": w.ssid, "signal": w.signal}))
                        .unwrap_or(Value::Null),
                );
                let r = net::radios();
                out.put("radios", json!({"wifi": r.wifi, "bluetooth": r.bluetooth}));
            }
            // The battery is watched even when its module is hidden: low and plugged-in events are worth telling.
            if due(&mut t_bat, 5000) {
                let b = sysbar::battery();
                out.put(
                    "battery",
                    b.map(|b| json!({"percent": b.percent, "charging": b.charging}))
                        .unwrap_or(Value::Null),
                );
                if let Some(b) = b {
                    if let Some(ev) = watch.update(b.percent, b.charging) {
                        let (title, body) = match ev {
                            BatteryEvent::Plugged => {
                                ("Charging".to_string(), format!("{}%", b.percent))
                            }
                            BatteryEvent::Unplugged => {
                                ("On battery".to_string(), format!("{}%", b.percent))
                            }
                            BatteryEvent::Low => {
                                ("Battery low".to_string(), format!("{}% left", b.percent))
                            }
                            BatteryEvent::Critical => (
                                "Battery very low".to_string(),
                                format!("{}% left, plug in soon", b.percent),
                            ),
                            BatteryEvent::Full => {
                                ("Fully charged".to_string(), "You can unplug".to_string())
                            }
                        };
                        sys.notice("battery", "Battery", &title, &body);
                    }
                }
            }
            if has("media") && due(&mut t_media, 1000) {
                let now = media::now_playing();
                // The cover is fetched only when the track changes, and sent on its own so it is not repeated every second.
                let key = now.as_ref().map(|m| format!("{}\0{}", m.title, m.artist));
                if key != media_key {
                    media_key = key;
                    let art = media_key
                        .as_ref()
                        .and_then(|_| media::cover())
                        .map(|(mime, b)| {
                            format!(
                                "data:{mime};base64,{}",
                                base64::engine::general_purpose::STANDARD.encode(b)
                            )
                        });
                    out.put("mediaArt", art.map(Value::from).unwrap_or(Value::Null));
                }
                out.put(
                    "media",
                    now.map(|m| {
                        json!({"title": m.title, "artist": m.artist, "playing": m.playing,
                               "pos": m.position_ms, "dur": m.duration_ms, "at": m.updated_ms, "seek": m.can_seek})
                    })
                    .unwrap_or(Value::Null),
                );
            }
            if has("toggles") && due(&mut t_tog, 2000) {
                out.put(
                    "toggles",
                    json!({"dark": sysbar::dark_mode(), "dnd": if toasts_hidden { sys.muted.load(Ordering::SeqCst) } else { !sysbar::notifications_on() }}),
                );
            }
            if cfg.clip_on && has("clipboard") && due(&mut t_clip, 300) {
                let seq = clipboard::sequence();
                if seq != clip_seq {
                    clip_seq = seq;
                    // Copies marked private (password managers) are never recorded.
                    if !clipboard::is_private() {
                        if let Some(t) = clipboard::read_text() {
                            lock(&sys.clip).push(&t);
                        }
                    }
                    clip_changed = true;
                }
                if clip_changed {
                    clip_changed = false;
                    let items =
                        serde_json::to_value(lock(&sys.clip).items()).unwrap_or(Value::Null);
                    out.put("clip", items);
                }
            }

            // Windows notifications, only when the user switched them on (Windows asks for permission the first time).
            if cfg.notifications {
                if toast_access.is_none() {
                    let a = notify::access(true);
                    toast_access = Some(a);
                    if a != notify::Access::Allowed {
                        let why = match a {
                            notify::Access::Unavailable => "Windows does not let this app read notifications.",
                            _ => "Permission was not given. Allow it in Windows Settings, Privacy, Notifications.",
                        };
                        sys.notice("info", "Orbit", "Notifications are not available", why);
                    }
                }
                // Only when Orbit can really read them are Windows' own pop-ups switched off: never both off.
                let want_hidden = cfg.hide_toasts && toast_access == Some(notify::Access::Allowed);
                if want_hidden != toasts_hidden {
                    toasts_hidden = want_hidden;
                    sync_toasts(&lock(&sys.cfg).dir, want_hidden);
                }
                if toast_access == Some(notify::Access::Allowed) && due(&mut t_toast, 500) {
                    let now: Vec<notify::Toast> =
                        notify::current(|aumid| !logos.contains_key(aumid));
                    toast_list = now.iter().map(|t| (t.id, t.app.clone())).collect();
                    acked.retain(|id| toast_list.iter().any(|t| t.0 == *id));
                    for t in &now {
                        if !logos.contains_key(&t.aumid) {
                            logos.insert(t.aumid.clone(), t.logo.clone());
                        }
                    }
                    match seen_toasts.as_mut() {
                        None => seen_toasts = Some(now.iter().map(|t| t.id).collect()),
                        Some(seen) => {
                            for t in &now {
                                if seen.insert(t.id) && !sys.muted.load(Ordering::SeqCst) {
                                    let logo = logos.get(&t.aumid).and_then(|l| l.as_deref());
                                    sys.notice_with(
                                        "toast",
                                        &t.app,
                                        &t.title,
                                        &t.body,
                                        Some(t.id),
                                        logo,
                                    );
                                }
                            }
                            seen.retain(|id| now.iter().any(|t| t.id == *id));
                        }
                    }
                }
            } else {
                toast_access = None;
                seen_toasts = None;
                toast_list.clear();
                acked.clear();
                if toasts_hidden {
                    toasts_hidden = false;
                    sync_toasts(&lock(&sys.cfg).dir, false);
                }
            }

            sys.hidden.store(toasts_hidden, Ordering::SeqCst);

            if due(&mut t_pill, 1000) {
                let (events_on, dl_on, path) = {
                    let c = lock(&sys.cfg);
                    (c.pill_events, c.pill_downloads, c.pill_calendar.clone())
                };
                if events_on && (path != events_path || due(&mut t_events, 30_000)) {
                    events = load_calendar(&path);
                    events_path = path;
                } else if !events_on {
                    events.clear();
                    events_path.clear();
                }
                if dl_on {
                    if due(&mut t_dl, 2000) {
                        download = latest_download();
                    }
                } else {
                    download = None;
                }
                let now = unix_now();
                let next = pill::next_event(&events, now, pill::EVENT_WINDOW_SECS)
                    .map(|e| (e.title.clone(), e.start - now));
                let wanted = pill::pick(
                    sys.timer_on.load(Ordering::SeqCst),
                    next.as_ref().map(|n| n.1),
                    download.is_some(),
                );
                let slot = hold.update(started.elapsed().as_millis() as u64, wanted);
                let text = match (slot, &next, &download) {
                    (pill::Slot::Imminent | pill::Slot::Event, Some((t, s)), _) => {
                        pill::event_text(t, *s)
                    }
                    (pill::Slot::Download, _, Some(name)) => format!("Downloading {name}"),
                    _ => String::new(),
                };
                out.put("pill", json!({"slot": slot.name(), "text": text}));
            }

            if !out.map.is_empty()
                && proxy
                    .send_event(Ev::BarSys(Value::Object(out.map)))
                    .is_err()
            {
                break;
            }
        }
    });
}

/// Keeps the Windows taskbar hidden while `want_hidden`, and gives it back afterwards. The setting found before the first change is
/// written to `taskbar-state.json` in `dir`, so even after a crash the next start (or the next call) restores it.
pub fn sync_taskbar(dir: &Path, want_hidden: bool) {
    let file = dir.join("taskbar-state.json");
    let saved: Option<bool> = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["wasAutohide"].as_bool());
    if want_hidden {
        if saved.is_none() {
            let was = sysbar::taskbar_autohide();
            let _ = std::fs::write(&file, json!({"wasAutohide": was}).to_string());
        }
        if !sysbar::taskbar_autohide() {
            sysbar::set_taskbar_autohide(true);
        }
        // Auto-hide alone still slides the taskbar in at the screen edge: it is hidden outright too.
        sysbar::set_taskbar_shown(false);
    } else if let Some(was) = saved {
        sysbar::set_taskbar_shown(true);
        sysbar::set_taskbar_autohide(was);
        let _ = std::fs::remove_file(&file);
    }
}

/// Keeps Windows' own notification pop-ups switched off while `want_off`, and gives them back afterwards. The setting found before
/// the first change is written to `toast-state.json` in `dir`, so even after a crash the next start restores it. The notifications
/// themselves are not lost: Windows still lists them, and the island reads that list.
pub fn sync_toasts(dir: &Path, want_off: bool) {
    let file = dir.join("toast-state.json");
    let saved: Option<bool> = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["wasOn"].as_bool());
    if want_off {
        if saved.is_none() {
            let _ = std::fs::write(
                &file,
                json!({"wasOn": sysbar::notifications_on()}).to_string(),
            );
        }
        if sysbar::notifications_on() {
            sysbar::set_notifications(false);
        }
    } else if let Some(was) = saved {
        sysbar::set_notifications(was);
        let _ = std::fs::remove_file(&file);
    }
}

/// The files a user dropped on the bar, read for the chat: at most 5, the kinds the chat accepts (pictures, PDFs, text), within the
/// chat's size limits. Each is `{name, mime, data}` with the content in base64. Folders and other kinds are skipped.
pub fn read_dropped(paths: &[std::path::PathBuf]) -> Vec<Value> {
    const IMAGE: u64 = 5_000_000;
    const PDF: u64 = 10_000_000;
    const TEXT: u64 = 50_000;
    const TOTAL: u64 = 20_000_000;
    const TEXT_EXT: [&str; 22] = [
        "txt", "md", "csv", "json", "xml", "yml", "yaml", "log", "js", "ts", "py", "java", "c",
        "cpp", "cs", "go", "rs", "php", "sql", "sh", "html", "css",
    ];
    let mut out = Vec::new();
    let mut total = 0u64;
    for p in paths.iter().take(5) {
        let Ok(meta) = std::fs::metadata(p) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let (mime, limit) = match ext.as_str() {
            "png" => ("image/png", IMAGE),
            "jpg" | "jpeg" => ("image/jpeg", IMAGE),
            "webp" => ("image/webp", IMAGE),
            "gif" => ("image/gif", IMAGE),
            "pdf" => ("application/pdf", PDF),
            e if TEXT_EXT.contains(&e) => ("text/plain", TEXT),
            _ => continue,
        };
        if meta.len() > limit || total + meta.len() > TOTAL {
            continue;
        }
        let Ok(bytes) = std::fs::read(p) else {
            continue;
        };
        total += bytes.len() as u64;
        out.push(json!({
            "name": name,
            "mime": mime,
            "data": base64::engine::general_purpose::STANDARD.encode(bytes),
        }));
    }
    out
}
