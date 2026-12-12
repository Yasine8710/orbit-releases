//! Orbit (Rust): tray app, ring menu, result card. Phase 1 core flow.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod agent_run;
mod bar_sys;
mod bar_win;
mod chat_win;
mod find_llm;
mod find_rt;
mod find_win;
mod keymap;
mod overlay;
mod pipeline;
mod screen_tool;
mod settings_ipc;
mod settings_win;
mod speech;
mod store;
mod updater;
mod voice;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use orbit_core::actions::{ring_actions, Action, TOOLS};
use orbit_core::kind::{classify_selection, order_action_ids};
use orbit_core::layout::{menu_size, LIST_OFFSET, RING};
use orbit_core::place::{place_popup, Pt, Rect};
use orbit_core::settings::MenuStyle;
use orbit_providers::CancellationToken;
use orbit_win::{capture::Capture, clipboard, keys, screen};
use overlay::{Overlay, Win};
use pipeline::{Popup, Shared};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::event::Event;
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopWindowTarget};
use tokio::sync::watch;
use wry::{WebContext, WebViewExtWindows};

pub enum Ev {
    Tick,
    Hotkey(u32),
    Ipc(Win, String),
    Loaded(Win),
    Captured(u64, String),
    ShowPopup(Popup, Option<CancellationToken>),
    Partial(String),
    ClosePopup,
    AskText(tokio::sync::oneshot::Sender<String>),
    Warm,
    RefreshUi,
    OpenSettings,
    ToggleChat,
    Startup,
    Speech(u64, &'static str, Value),
    SpeechText(u64, Result<String, String>),
    SpeakKey(bool),
    StopSpeaking,
    SpeakText(String, bool),
    SpeakAnswer(String),
    SpeakTest(String, f64),
    CaptureDone,
    Transcript(u64, Result<String, orbit_providers::ProviderError>),
    VoiceEnable(bool),
    PressVoice(bool),
    ScreenTool(String, screen_tool::Cap),
    ScreensGrabbed(String, screen_tool::Cap, Vec<orbit_win::shots::Shot>),
    ScreenToolDone,
    AgentRender(Value),
    AgentAsk(Value, tokio::sync::oneshot::Sender<bool>),
    AgentResolve,
    AgentEnded(String, bool),
    FlashPointer,
    SystemTheme,
    FindStatus,
    FindResults(Value),
    /// Resolves a pending `window.orbit.find*` call of the Find window from a background thread.
    FindResolve(u64, Value),
    ToggleFind,
    /// The Find window finished going back into the island: hide it now (unless it was opened again meanwhile).
    FindHide,
    UpdateCheck(Option<u64>),
    UpdateResult(Option<u64>, Result<Option<orbit_core::update::Release>, ()>),
    UpdateDownloaded(Result<std::path::PathBuf, String>),
    UpdateOpen,
    ApplyUpdate,
    ShowRingWithText(String),
    /// Lay the Orbit Bar out from its config (create, show, move or remove it).
    BarApply,
    BarToggle,
    /// Safe mode: the bar off and the Windows taskbar back, from the tray or from Settings.
    BarSafe,
    /// Processor load, memory load and the screen a full screen app owns (if any), twice a second while the bar is on.
    BarStats(u32, u32, Option<orbit_win::topbar::Rect>),
    /// What the bar's background thread found (windows, volume, Wi-Fi, battery, media, clipboard, toggles), changed parts only.
    BarSys(Value),
    /// The pointer moved one bar's hover sequence on a step (ring, cancel, open, close).
    BarStep(u32, orbit_core::bar::Step),
    /// One bar's Fluid island pointer logic moved: peek, open, close.
    BarFluid(u32, orbit_core::island::FluidStep),
    /// The Windows key was tapped alone while Orbit Bar takes it (see orbit_win::kbhook).
    WinTap,
    /// A volume key changed the volume (level, muted): the island shows it instead of Windows' pop-up.
    BarOsd(u32, bool),
    /// Files were dragged over a bar, dropped on it, or the drag left.
    BarDrop(u32, bar_win::DropEv),
    ShowTutorial,
    FirstRunDone,
    Chat(&'static str, Value),
    Resolve(u64, Value),
    Quit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Nav {
    Up,
    Down,
    Enter,
    Digit(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PopupKey {
    Copy,
    Replace,
    Follow,
    Dismiss,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Ring,
    Chat,
    Find,
    TutorialNext,
    AgentEnter,
    Speak,
    Translate,
    Voice,
    Agent,
    Nav(Nav),
    Popup(PopupKey),
    Esc,
    /// The Orbit Bar's own shortcut: open it for the keyboard, or leave.
    BarKey,
    /// A key that drives the bar while it is in keyboard mode.
    BarNav(BarNavKey),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BarNavKey {
    Left,
    Right,
    Up,
    Down,
    Enter,
    Esc,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EscOwner {
    Menu,
    Popup,
    Tutorial,
    Speech,
    Voice,
    Region,
    Agent,
    AgentConfirm,
}

// Card geometry in DIP, as in Orbit.
const M: f64 = 24.0; // transparent margin around the card for its shadow
const W: f64 = 400.0 + 2.0 * M;
const H_MAX: f64 = 380.0;
const H_CAP: f64 = 640.0;
const H_MIN: f64 = 150.0;
const FIXED_H: f64 = 340.0; // an answer box never grows past this until the user asks for the full answer
const OFFSET: f64 = 12.0;
const CHORD_RELEASE: Duration = Duration::from_millis(150); // let the user release the hotkey keys before the capture sends Ctrl+C
const AUTO_HIDE: Duration = Duration::from_secs(10);
const MAX_NUMBER_KEYS: usize = 9;

#[derive(Default)]
struct RingState {
    items: Vec<Action>,
    index: usize,
    touched: bool,
    style: Option<MenuStyle>,
    open_id: u64,
    cap: Option<watch::Receiver<Option<String>>>,
    from_screen: bool,
    nav_ids: Vec<u32>,
    hide_at: Option<Instant>,
}

struct CardState {
    kind: &'static str,
    last_text: String,
    following: bool,
    pinned: bool,
    anchor: (f64, f64),
    cur_height: f64,
    expanded: bool,
    close_at: Option<Instant>,
    close_left: Option<Duration>,
    close_seconds: u32,
    editing: bool,
    fg: isize,
    cancel: Option<CancellationToken>,
    key_ids: Vec<u32>,
}

impl Default for CardState {
    fn default() -> Self {
        CardState {
            kind: "loading",
            last_text: String::new(),
            following: false,
            pinned: false,
            anchor: (0.0, 0.0),
            cur_height: H_MAX,
            expanded: false,
            close_at: None,
            close_left: None,
            close_seconds: 0,
            editing: false,
            fg: 0,
            cancel: None,
            key_ids: vec![],
        }
    }
}

struct App {
    shared: Arc<Shared>,
    find: Arc<find_rt::FindRt>,
    find_win: Option<find_win::FindWin>,
    /// A spoken search is waiting for its results, so a count can be read aloud when they arrive.
    find_voice_pending: bool,
    /// The Find window is going back into the island and hides when it gets there (`Ev::FindHide`).
    find_leaving: bool,
    /// One bar per screen that shows one (see `bar_sync`).
    bars: Vec<bar_win::BarWin>,
    bar_cfg: orbit_core::bar::BarConfig,
    /// Tells the stats thread whether the bar is on, so it samples only then.
    bar_on: Arc<AtomicBool>,
    /// What the hover thread needs of each bar: its screen, where its page put things, its flags.
    bar_slots: bar_win::Slots,
    /// The id the next bar window gets.
    bar_next_id: u32,
    /// A bar is being driven from the keyboard, and which one.
    bar_nav: bool,
    bar_nav_id: u32,
    /// The bar is in Always mode: no ring, no hover logic.
    bar_always: Arc<AtomicBool>,
    /// Fluid island: on, open on hover, fold delay in ms.
    bar_fluid: Arc<AtomicBool>,
    bar_hover_open: Arc<AtomicBool>,
    bar_fold: Arc<AtomicU32>,
    sys: Arc<bar_sys::Sys>,
    tray_bar: tray_icon::menu::MenuItem,
    tray_bar_safe: tray_icon::menu::MenuItem,
    rt: tokio::runtime::Handle,
    mgr: GlobalHotKeyManager,
    hk: HashMap<u32, Target>,
    keys: HashMap<u32, HotKey>,
    web: WebContext,
    ring: Option<Overlay>,
    card: Option<Overlay>,
    settings: Option<settings_win::SettingsWin>,
    flash: Option<Overlay>,
    flash_hide: Option<Instant>,
    manual: Option<Overlay>,
    manual_tx: Option<tokio::sync::oneshot::Sender<String>>,
    bound: HashMap<&'static str, (String, u32)>,
    chat: Option<chat_win::ChatWin>,
    speech: speech::SpeechState,
    voice: voice::VoiceState,
    agent: agent_run::AgentState,
    upd: updater::UpdState,
    tray_menu: tray_icon::menu::Menu,
    tray_update: tray_icon::menu::MenuItem,
    region: Option<screen_tool::RegionSession>,
    screen_tool: bool,
    capturing: bool,
    tutorial: Option<Overlay>,
    tutorial_keys: Vec<u32>,
    after_tour: bool,
    shortcut_error: bool,
    tray: tray_icon::TrayIcon,
    tray_tutorial: tray_icon::menu::MenuItem,
    tray_translate: tray_icon::menu::MenuItem,
    tray_stop: tray_icon::menu::MenuItem,
    tray_chat: tray_icon::menu::MenuItem,
    tray_find: tray_icon::menu::MenuItem,
    theme: wry::Theme,
    ui_lang: orbit_core::i18n::UiLang,
    tray_settings: tray_icon::menu::MenuItem,
    tray_quit: tray_icon::menu::MenuItem,
    rs: RingState,
    cs: CardState,
    esc: Vec<EscOwner>,
    esc_id: Option<u32>,
    ticking: Arc<AtomicBool>,
    proxy: tao::event_loop::EventLoopProxy<Ev>,
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi.max(lo))
}

impl App {
    // ---- hotkeys -------------------------------------------------------------------------------

    fn reg(&mut self, accel: &str, target: Target) -> Option<u32> {
        let hot = keymap::parse(accel)?;
        self.mgr.register(hot).ok()?;
        self.keys.insert(hot.id(), hot);
        self.hk.insert(hot.id(), target);
        Some(hot.id())
    }

    fn unregister(&mut self, id: u32) {
        if let Some(h) = self.keys.remove(&id) {
            let _ = self.mgr.unregister(h);
        }
        self.hk.remove(&id);
    }

    fn claim_escape(&mut self, owner: EscOwner) {
        self.esc.retain(|o| *o != owner);
        self.esc.push(owner);
        self.sync_escape();
    }

    fn release_escape(&mut self, owner: EscOwner) {
        self.esc.retain(|o| *o != owner);
        self.sync_escape();
    }

    fn sync_escape(&mut self) {
        match (self.esc.is_empty(), self.esc_id) {
            (false, None) => self.esc_id = self.reg("Escape", Target::Esc),
            (true, Some(id)) => {
                self.unregister(id);
                self.esc_id = None;
            }
            _ => {}
        }
    }

    fn on_escape(&mut self) {
        match self.esc.last().copied() {
            Some(EscOwner::Menu) => self.ring_hide(),
            Some(EscOwner::Tutorial) => self.close_tutorial(),
            Some(EscOwner::Speech) => self.stop_speaking(),
            Some(EscOwner::Voice) => self.voice_cancel(),
            Some(EscOwner::Region) => self.region_end(None),
            Some(EscOwner::Agent) => self.agent_escape(),
            Some(EscOwner::AgentConfirm) => self.agent_resolve(false),
            Some(EscOwner::Popup) => {
                if self.cs.editing {
                    self.end_edit(true);
                } else {
                    self.dismiss();
                }
            }
            None => {}
        }
    }

    fn update_ticking(&self) {
        let on = self.flash_hide.is_some()
            || self.speech.win.as_ref().is_some_and(|c| c.visible)
            || self.voice.phase != voice::Phase::Idle
            || self.voice.blocked
            || self.region.is_some()
            || self.agent.finish_pending()
            || self.ring.as_ref().is_some_and(|r| r.visible)
            || self.card.as_ref().is_some_and(|c| c.visible);
        self.ticking.store(on, Ordering::SeqCst);
    }

    // ---- ring ----------------------------------------------------------------------------------

    fn ring_open(&self) -> bool {
        self.ring.as_ref().is_some_and(|r| r.visible)
    }

    fn toggle_ring(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if self.tutorial.as_ref().is_some_and(|t| t.visible)
            || self.screen_tool
            || self.voice_busy()
        {
            return;
        }
        self.stop_speaking(); // opening the ring takes over Esc, so any speech stops first
        if self.ring_open() {
            self.ring_hide();
        } else {
            self.ring_show(target, None);
            self.flash(target); // after the ring, so the brackets sit above it
        }
    }

    /// The brackets, if Highlight pointer is on.
    fn flash(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if self.shared.store.load_settings().highlight_pointer {
            self.flash_pointer(target);
        }
    }

    /// The read-aloud and translate-and-read shortcuts. Pressing one again while speaking stops it.
    fn speak_key(&mut self, target: &EventLoopWindowTarget<Ev>, translate: bool) {
        if self.tutorial.as_ref().is_some_and(|t| t.visible) || self.voice_busy() {
            return;
        }
        if self.is_speaking() {
            return self.stop_speaking();
        }
        if self.capturing || self.screen_tool {
            return;
        }
        self.capturing = true;
        self.flash(target);
        let shared = self.shared.clone();
        self.rt
            .spawn(pipeline::run_speak_capture(shared, translate));
    }

    /// Flashes corner brackets around the pointer; the page restarts its animation each time.
    pub(crate) fn flash_pointer(&mut self, target: &EventLoopWindowTarget<Ev>) {
        const SIZE: f64 = 96.0; // square window centred on the pointer
        if self.flash.is_none() {
            let html = include_str!("../../../ui/pointer-flash/flash.html");
            let f = Overlay::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                Win::Flash,
                html,
                (SIZE, SIZE),
            );
            f.click_through();
            self.flash = Some(f);
        }
        let (cx, cy) = screen::cursor();
        let s = screen::monitor_at(cx, cy).scale;
        let side = (SIZE * s).round();
        if let Some(f) = self.flash.as_mut() {
            f.set_bounds(
                (cx - side / 2.0) as i32,
                (cy - side / 2.0) as i32,
                side as u32,
                side as u32,
            );
            f.show();
            f.eval("play()"); // after show: a hidden page does not run animations
        }
        self.flash_hide = Some(Instant::now() + Duration::from_millis(650));
        self.update_ticking();
    }

    // ---- paste box -----------------------------------------------------------------------------

    /// Opens a small paste box; the answer is the text, or "" if cancelled.
    fn ask_text(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        tx: tokio::sync::oneshot::Sender<String>,
    ) {
        self.settle_manual(String::new()); // a box that is already open is abandoned
        const W: f64 = 468.0; // card 420 plus a 24px transparent margin for its shadow
        const H: f64 = 316.0;
        let html = include_str!("../../../ui/manual-input/manual.html");
        let mut w = Overlay::new(
            target,
            self.proxy.clone(),
            &mut self.web,
            Win::Manual,
            html,
            (W, H),
        );
        let (cx, cy) = screen::cursor();
        let m = screen::monitor_at(cx, cy);
        let (pw, ph) = ((W * m.scale).round(), (H * m.scale).round());
        w.set_bounds(
            (m.work.x + (m.work.w - pw) / 2.0) as i32,
            (m.work.y + (m.work.h - ph) / 2.0) as i32,
            pw as u32,
            ph as u32,
        );
        w.show_focused();
        self.manual = Some(w);
        self.manual_tx = Some(tx);
    }

    fn settle_manual(&mut self, text: String) {
        self.manual = None;
        if let Some(tx) = self.manual_tx.take() {
            let _ = tx.send(text);
        }
    }

    /// Opens the menu. With `screen_text` (read from the screen by OCR) it offers only the text actions, ordered for that text,
    /// and nothing is captured from the focused app; otherwise the screen tools follow the text actions.
    fn ring_show(&mut self, target: &EventLoopWindowTarget<Ev>, screen_text: Option<String>) {
        let cfg = self.shared.store.load_settings();
        let mut items = ring_actions(&cfg.custom_actions, &cfg.builtin_overrides);
        let from_screen = screen_text.is_some();
        if !from_screen {
            items.extend(TOOLS.iter().map(|(id, label)| Action {
                id: (*id).into(),
                label: (*label).into(),
            }));
        } else if let Some(t) = &screen_text {
            let ids: Vec<String> = items.iter().map(|a| a.id.clone()).collect();
            let order = order_action_ids(&ids, classify_selection(Some(t))); // only the kind is derived; the text is never logged
            let mut by_id: HashMap<String, Action> =
                items.drain(..).map(|a| (a.id.clone(), a)).collect();
            items = order.iter().filter_map(|i| by_id.remove(i)).collect();
        }
        let style = cfg.menu_style;
        self.ensure_ring(target, style, items.len());
        self.rs.items = items;
        self.rs.index = 0;
        self.rs.touched = false;
        self.rs.from_screen = from_screen;
        self.rs.open_id += 1;
        let id = self.rs.open_id;
        self.ring_follow();
        self.ring_send(true);
        if let Some(r) = self.ring.as_mut() {
            r.show();
        }
        self.bind_nav_keys();
        self.claim_escape(EscOwner::Menu);
        self.rs.hide_at = Some(Instant::now() + AUTO_HIDE);
        let (tx, rx) = watch::channel(None);
        self.rs.cap = Some(rx);
        if let Some(t) = screen_text {
            let _ = tx.send(Some(t)); // the text is already known
        } else {
            // Capture the selection once the ring is up, then move the relevant actions first.
            let shared = self.shared.clone();
            std::thread::spawn(move || {
                std::thread::sleep(CHORD_RELEASE);
                let text = shared.capture.capture_selection();
                let _ = tx.send(Some(text.clone()));
                let _ = shared.proxy.send_event(Ev::Captured(id, text));
            });
        }
        self.update_ticking();
    }

    /// Creates the ring window for a style (hidden) unless one for that style exists.
    fn ensure_ring(&mut self, target: &EventLoopWindowTarget<Ev>, style: MenuStyle, count: usize) {
        if self.rs.style != Some(style) {
            self.ring = None; // the other style is a different page
        }
        if self.ring.is_none() {
            let (w, h) = menu_size(style, count);
            let html = if style == MenuStyle::List {
                include_str!("../../../ui/radial-menu/list.html")
            } else {
                include_str!("../../../ui/radial-menu/menu.html")
            };
            let r = Overlay::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                Win::Ring,
                html,
                (w, h),
            );
            r.click_through(); // the ring is keyboard-driven; clicks go to the app underneath
            self.ring = Some(r);
            self.rs.style = Some(style);
        }
    }

    /// Builds the windows the first shortcut press needs, hidden, so it does not wait for WebView2 to start.
    fn warm_up(&mut self, target: &EventLoopWindowTarget<Ev>) {
        let cfg = self.shared.store.load_settings();
        let count = ring_actions(&cfg.custom_actions, &cfg.builtin_overrides).len() + TOOLS.len();
        self.ensure_ring(target, cfg.menu_style, count);
        self.ensure_card(target);
        self.apply_theme(&cfg);
    }

    fn ring_send(&mut self, reveal: bool) {
        let actions: Vec<Value> = self
            .rs
            .items
            .iter()
            .map(|a| json!({"id": a.id, "label": a.label}))
            .collect();
        let payload = json!({"actions": actions, "index": self.rs.index, "reveal": reveal});
        if let Some(r) = self.ring.as_mut() {
            r.emit("menu-state", &payload);
        }
    }

    fn ring_hide(&mut self) {
        self.rs.open_id += 1; // a capture still in flight must not reorder a closed ring
        self.rs.hide_at = None;
        self.unbind_nav_keys();
        self.release_escape(EscOwner::Menu);
        if let Some(r) = self.ring.as_mut() {
            r.hide();
        }
        self.update_ticking();
    }

    fn on_captured(&mut self, id: u64, text: String) {
        if id != self.rs.open_id || self.rs.touched || text.is_empty() || !self.ring_open() {
            return;
        }
        let ids: Vec<String> = self.rs.items.iter().map(|a| a.id.clone()).collect();
        let order = order_action_ids(&ids, classify_selection(Some(&text))); // only the kind is derived; the text is never logged
        let mut by_id: HashMap<String, Action> =
            self.rs.items.drain(..).map(|a| (a.id.clone(), a)).collect();
        self.rs.items = order.iter().filter_map(|i| by_id.remove(i)).collect();
        self.rs.index = 0;
        self.ring_send(false);
    }

    fn ring_follow(&mut self) {
        let Some(style) = self.rs.style else { return };
        let (cx, cy) = screen::cursor();
        let m = screen::monitor_at(cx, cy);
        let s = m.scale;
        let (w, h) = menu_size(style, self.rs.items.len());
        let (pw, ph) = (w * s, h * s);
        let (x, y) = if style == MenuStyle::List {
            let area = Rect {
                x: m.work.x,
                y: m.work.y,
                width: m.work.w,
                height: m.work.h,
            };
            let p = place_popup(Pt { x: cx, y: cy }, area, pw, ph, 0.0, LIST_OFFSET * s);
            (p.x, p.y)
        } else {
            (
                (clamp(cx - RING * s / 2.0, m.work.x, m.work.x + m.work.w - pw)).round(),
                (clamp(cy - RING * s / 2.0, m.work.y, m.work.y + m.work.h - ph)).round(),
            )
        };
        if let Some(r) = self.ring.as_ref() {
            r.set_bounds(x as i32, y as i32, pw.round() as u32, ph.round() as u32);
        }
    }

    fn bind_nav_keys(&mut self) {
        self.unbind_nav_keys();
        let n = self.rs.items.len().min(MAX_NUMBER_KEYS);
        let mut ids = vec![];
        let mut keys: Vec<(String, Nav)> = vec![
            ("Up".into(), Nav::Up),
            ("Left".into(), Nav::Up),
            ("Down".into(), Nav::Down),
            ("Right".into(), Nav::Down),
            ("Enter".into(), Nav::Enter),
        ];
        keys.extend((0..n).map(|i| ((i + 1).to_string(), Nav::Digit(i))));
        for (k, nav) in keys {
            if let Some(id) = self.reg(&k, Target::Nav(nav)) {
                ids.push(id);
            }
        }
        self.rs.nav_ids = ids;
    }

    fn unbind_nav_keys(&mut self) {
        for id in std::mem::take(&mut self.rs.nav_ids) {
            self.unregister(id);
        }
    }

    fn nav(&mut self, n: Nav) {
        if !self.ring_open() || self.rs.items.is_empty() {
            return;
        }
        let len = self.rs.items.len();
        match n {
            Nav::Up => {
                self.rs.touched = true;
                self.rs.index = (self.rs.index + len - 1) % len;
                self.ring_send(false);
            }
            Nav::Down => {
                self.rs.touched = true;
                self.rs.index = (self.rs.index + 1) % len;
                self.ring_send(false);
            }
            Nav::Enter => self.pick(self.rs.index),
            Nav::Digit(i) => {
                self.rs.touched = true;
                self.pick(i);
            }
        }
    }

    fn pick(&mut self, i: usize) {
        let Some(a) = self.rs.items.get(i).cloned() else {
            return;
        };
        let cap = self.rs.cap.take();
        self.ring_hide();
        let shared = self.shared.clone();
        let from_screen = std::mem::take(&mut self.rs.from_screen);
        self.rt
            .spawn(pipeline::run_pick(shared, a.id, cap, from_screen));
    }

    // ---- result card ---------------------------------------------------------------------------

    fn ensure_card(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if self.card.is_none() {
            let html = include_str!("../../../ui/result-popup/result.html");
            self.card = Some(Overlay::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                Win::Card,
                html,
                (W, H_MAX),
            ));
        }
    }

    /// Moves the card only when the target changed, so following never flickers.
    fn card_place(&mut self, height: f64) {
        self.cs.cur_height = height;
        let (cx, cy) = if self.cs.following {
            screen::cursor()
        } else {
            self.cs.anchor
        };
        let m = screen::monitor_at(cx, cy);
        let s = m.scale;
        let area = Rect {
            x: m.work.x,
            y: m.work.y,
            width: m.work.w,
            height: m.work.h,
        };
        let p = place_popup(
            Pt { x: cx, y: cy },
            area,
            (W - 2.0 * M) * s,
            (height - 2.0 * M) * s,
            M * s,
            OFFSET * s,
        );
        if let Some(c) = self.card.as_ref() {
            c.set_bounds(
                p.x as i32,
                p.y as i32,
                (W * s).round() as u32,
                (height * s).round() as u32,
            );
        }
    }

    /// The card may use up to 70% of the work area's height (at least H_MAX, at most H_CAP) so most answers fit without scrolling.
    fn max_height(&self) -> f64 {
        let (cx, cy) = if self.cs.following {
            screen::cursor()
        } else {
            self.cs.anchor
        };
        let m = screen::monitor_at(cx, cy);
        (m.work.h / m.scale * 0.7).floor().clamp(H_MAX, H_CAP)
    }

    fn arm_auto_close(&mut self, d: Duration) {
        self.cs.close_at = Some(Instant::now() + d);
    }

    fn clear_auto_close(&mut self) {
        self.cs.close_at = None;
        self.cs.close_left = None;
    }

    fn show_popup(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        popup: Popup,
        cancel: Option<CancellationToken>,
    ) {
        self.end_edit(false);
        if let Some(c) = cancel {
            self.cs.cancel = Some(c);
        }
        if let Popup::Result { text, .. } = &popup {
            self.cs.last_text = text.clone();
        }
        let kind = popup.kind();
        self.cs.kind = kind;
        self.cs.expanded = false;
        self.ensure_card(target);
        let cfg = self.shared.store.load_settings();
        let seconds = if kind == "loading" {
            0
        } else {
            cfg.popup_auto_close_seconds as u32
        };
        self.cs.close_seconds = seconds;
        let mut payload = popup.json();
        payload["autoCloseSeconds"] = json!(seconds);
        payload["fixedHeight"] = json!(FIXED_H - 2.0 * M);
        let visible = self.card.as_ref().is_some_and(|c| c.visible);
        if let Some(c) = self.card.as_mut() {
            c.emit("popup-state", &payload);
        }
        if kind == "loading" || !visible {
            self.cs.pinned = false; // a new request starts following again; its result keeps what streaming decided
        }
        self.cs.following = cfg.popup_follow_pointer && !self.cs.pinned;
        if !visible {
            self.cs.anchor = screen::cursor();
            self.card_place(if kind == "result" { FIXED_H } else { H_MIN });
            if let Some(c) = self.card.as_mut() {
                c.show();
            }
        }
        self.clear_auto_close();
        if seconds > 0 {
            self.arm_auto_close(Duration::from_secs(seconds as u64));
        }
        let can_replace = matches!(
            popup,
            Popup::Result {
                can_replace: true,
                ..
            }
        );
        self.bind_popup_keys(
            kind == "result",
            matches!(popup, Popup::Error { fix: true, .. }),
            can_replace,
        );
        self.update_ticking();
    }

    // Modifier-based global keys, bound only while the card is visible. Plain Enter/Esc would be swallowed in whatever app the user is typing in.
    fn bind_popup_keys(&mut self, copy: bool, settings: bool, replace: bool) {
        self.unbind_popup_keys();
        let mut ids = vec![];
        let mut want: Vec<(&str, PopupKey)> = vec![];
        if copy {
            want.push(("Control+Alt+C", PopupKey::Copy));
        }
        if replace {
            want.push(("Control+Alt+V", PopupKey::Replace));
        }
        if settings {
            want.push(("Control+Alt+S", PopupKey::Settings));
        }
        if copy {
            want.push(("Control+Alt+F", PopupKey::Follow));
        }
        want.push(("Control+Alt+D", PopupKey::Dismiss));
        for (a, k) in want {
            if let Some(id) = self.reg(a, Target::Popup(k)) {
                ids.push(id);
            }
        }
        self.cs.key_ids = ids;
        self.claim_escape(EscOwner::Popup); // Esc closes the box any time before its timer ends; while typing it only closes the input
    }

    fn unbind_popup_keys(&mut self) {
        for id in std::mem::take(&mut self.cs.key_ids) {
            self.unregister(id);
        }
        self.release_escape(EscOwner::Popup);
    }

    fn popup_key(&mut self, k: PopupKey) {
        match k {
            PopupKey::Copy => {
                if !self.cs.last_text.is_empty() {
                    clipboard::set_text(&self.cs.last_text);
                }
                self.close_popup();
            }
            PopupKey::Replace => {
                let text = self.cs.last_text.clone();
                self.close_popup();
                if !text.is_empty() {
                    let shared = self.shared.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(80)); // let the card go away so the app keeps focus
                        println!("action=replace chars={}", text.chars().count()); // never the text
                        shared.capture.replace_selection(&text);
                    });
                }
            }
            PopupKey::Follow => self.start_edit(),
            PopupKey::Dismiss => self.dismiss(),
            PopupKey::Settings => {
                self.close_popup();
                let _ = self.proxy.send_event(Ev::OpenSettings);
            }
        }
    }

    fn dismiss(&mut self) {
        if let Some(c) = &self.cs.cancel {
            c.cancel();
        }
        self.close_popup();
    }

    fn close_popup(&mut self) {
        self.end_edit(false);
        self.clear_auto_close();
        self.unbind_popup_keys();
        if let Some(c) = self.card.as_mut() {
            c.hide();
        }
        self.update_ticking();
    }

    // The only time the card takes the keyboard: it turns focusable just for the follow-up input. Copy, Replace and Esc stay global
    // shortcuts, so they work while typing. The countdown and the pointer-follow stop, or the box would vanish or dodge mid-sentence.
    fn start_edit(&mut self) {
        if self.cs.editing || self.cs.kind != "result" || self.card.is_none() {
            return;
        }
        self.cs.editing = true;
        self.clear_auto_close();
        if self.cs.following {
            self.cs.anchor = screen::cursor();
            self.cs.following = false;
        }
        // Note the app that has focus first: when the card lets go, Windows would hand focus to the taskbar, not to that app.
        self.cs.fg = keys::grab_foreground();
        if let Some(c) = self.card.as_mut() {
            c.set_focusable(true);
            c.emit("popup-edit", &json!(true));
        }
    }

    fn end_edit(&mut self, restart_timer: bool) {
        if !self.cs.editing {
            return;
        }
        self.cs.editing = false;
        let mut had_focus = false;
        if let Some(c) = self.card.as_mut() {
            had_focus = c.is_focused();
            c.set_focusable(false);
            c.emit("popup-edit", &json!(false));
        }
        if had_focus {
            keys::restore_foreground(self.cs.fg);
        }
        if restart_timer && self.cs.close_seconds > 0 {
            self.arm_auto_close(Duration::from_secs(self.cs.close_seconds as u64));
        }
    }

    fn card_ipc(&mut self, msg: &Value) {
        let ch = msg["ch"].as_str().unwrap_or("");
        let a = &msg["a"][0];
        match ch {
            "popup-ask" => self.start_edit(),
            "popup-followup" => {
                if let Some(q) = a
                    .as_str()
                    .filter(|q| self.cs.editing && !q.trim().is_empty())
                {
                    self.end_edit(false);
                    let shared = self.shared.clone();
                    self.rt
                        .spawn(pipeline::run_follow_up(shared, q.to_string()));
                }
            }
            "popup-copy" => {
                if !self.cs.last_text.is_empty() {
                    clipboard::set_text(&self.cs.last_text);
                }
            }
            // Hover pauses the countdown. The window never takes focus but still receives mouse events.
            "popup-hover" => match a.as_bool() {
                Some(true) => {
                    if let Some(at) = self.cs.close_at.take() {
                        self.cs.close_left = Some(at.saturating_duration_since(Instant::now()));
                    }
                }
                Some(false) => {
                    if let Some(left) = self.cs.close_left.take().filter(|d| !d.is_zero()) {
                        self.arm_auto_close(left);
                    }
                }
                None => {}
            },
            "popup-cancel" => {
                if let Some(c) = &self.cs.cancel {
                    c.cancel();
                }
            }
            "popup-expand" => {
                if let Some(open) = a.as_bool() {
                    self.cs.expanded = open; // the page re-measures right after and sends popup-size
                }
            }
            "popup-settings" => {
                self.close_popup();
                let _ = self.proxy.send_event(Ev::OpenSettings);
            }
            // The page measures its own content so short states do not leave a void above the buttons.
            "popup-size" => {
                let Some(content) = a.as_f64().filter(|v| v.is_finite()) else {
                    return;
                };
                let needed = (content + 2.0 * M).round();
                let fixed = self.cs.kind == "result" && !self.cs.expanded;
                let max = if fixed { FIXED_H } else { self.max_height() };
                let height = needed.max(H_MIN).min(max);
                // Text taller than the box has to be scrolled, while streaming as well as in the finished answer. A card that
                // keeps dodging the pointer can never be reached, so it stays put.
                if needed > max.min(FIXED_H) && !self.cs.pinned {
                    self.cs.pinned = true;
                    if self.cs.following {
                        self.cs.anchor = screen::cursor();
                        self.cs.following = false;
                    }
                }
                let s = screen::monitor_at(screen::cursor().0, screen::cursor().1).scale;
                if self
                    .card
                    .as_ref()
                    .is_some_and(|c| c.height() != (height * s).round() as u32)
                {
                    self.card_place(height);
                }
            }
            _ => {}
        }
    }

    // ---- first-run tour and notice ----------------------------------------------------------------

    /// Full-screen guided tour. Keys, Esc and the page's own button end it.
    fn start_tutorial(&mut self, target: &EventLoopWindowTarget<Ev>, after_tour: bool) {
        if self.tutorial.as_ref().is_some_and(|t| t.visible) {
            return;
        }
        self.after_tour = after_tour;
        let cfg = self.shared.store.load_settings();
        let keys = orbit_core::tutorial::TourKeys {
            ring: &cfg.shortcut,
            speak: &cfg.speak_shortcut,
            translate: &cfg.translate_shortcut,
            voice: &cfg.voice_shortcut,
            agent: &cfg.agent_shortcut,
            chat: &cfg.chat_shortcut,
        };
        let steps = orbit_core::tutorial::build_steps(&keys, self.ui_lang);
        let (area, s) = screen::primary();
        let (w, h) = (area.w / s, area.h / s); // DIP
                                               // Where the tray icon is, so the tour can point at it; a corner guess when it is not on this display.
        let tray = self
            .tray
            .rect()
            .map(|r| {
                (
                    r.position.x + r.size.width as f64 / 2.0,
                    r.position.y + r.size.height as f64 / 2.0,
                )
            })
            .filter(|(x, y)| {
                *x >= area.x && *x < area.x + area.w && *y >= area.y && *y < area.y + area.h
            })
            .map(|(x, y)| ((x - area.x) / s, (y - area.y) / s))
            .unwrap_or((w - 60.0, h - 24.0));
        let html = include_str!("../../../ui/tutorial/tutorial.html");
        let mut t = Overlay::new(
            target,
            self.proxy.clone(),
            &mut self.web,
            Win::Tutorial,
            html,
            (w, h),
        );
        t.set_bounds(area.x as i32, area.y as i32, area.w as u32, area.h as u32);
        t.emit(
            "tutorial-start",
            &json!({"steps": steps, "tray": {"x": tray.0, "y": tray.1}}),
        );
        t.show();
        self.tutorial = Some(t);
        for k in ["Enter", "Right"] {
            if let Some(id) = self.reg(k, Target::TutorialNext) {
                self.tutorial_keys.push(id);
            }
        }
        self.claim_escape(EscOwner::Tutorial);
    }

    fn close_tutorial(&mut self) {
        if self.tutorial.is_none() {
            return;
        }
        self.release_escape(EscOwner::Tutorial);
        for id in std::mem::take(&mut self.tutorial_keys) {
            self.unregister(id);
        }
        self.shared.store.write_marker("tutorial-done");
        self.tutorial = None;
        if std::mem::take(&mut self.after_tour) {
            self.run_after_tour();
        }
    }

    /// The privacy notice, once; then, if a shortcut could not be registered, Settings opens so the user can pick another one.
    fn run_after_tour(&mut self) {
        let (shared, lang) = (self.shared.clone(), self.ui_lang);
        std::thread::spawn(move || {
            if !shared.store.marker_seen("first-run-ack") {
                let (title, message, detail) = orbit_core::first_run::notice(lang);
                orbit_win::dialog::info(&title, &message, &detail);
                shared.store.write_marker("first-run-ack");
            }
            let _ = shared.proxy.send_event(Ev::FirstRunDone);
        });
    }

    // ---- chat ----------------------------------------------------------------------------------

    /// The chat shortcut: hides the window when it is in front, otherwise brings it up in the middle of the display in use.
    fn toggle_chat(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if self.chat.is_none() {
            let cfg = self.shared.store.load_settings();
            let dark = self
                .dark(&cfg)
                .unwrap_or_else(orbit_win::theme::apps_use_dark);
            self.chat = Some(chat_win::ChatWin::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                dark,
            ));
        }
        let live = self.island_live();
        let Some(c) = self.chat.as_mut() else { return };
        if c.is_open() {
            c.hide();
            return;
        }
        let fresh = !c.is_visible();
        if fresh {
            if live {
                c.place_under_island();
            } else {
                c.place();
            }
        }
        c.show();
        c.emit("chat-focus", &Value::Null);
        if fresh && live {
            let enter = self.island_launch("chat");
            if let Some(c) = self.chat.as_mut() {
                c.emit("win-enter", &enter);
            }
        }
    }

    /// Orbit Bar's island is on the main screen (Hidden mode, so the island is what rests at the top): Chat, Find and the voice come
    /// out of it.
    pub(crate) fn island_live(&self) -> bool {
        self.bar_cfg.enabled
            && self.bar_cfg.mode == orbit_core::bar::BarMode::Hidden
            && self.bars.iter().any(|b| b.mon().primary)
    }

    /// Installs the keyboard hook once. A volume key goes to one worker thread, in order, so quick presses never lose a step.
    fn start_key_hook(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel::<i32>();
        let osd = std::sync::Mutex::new(self.proxy.clone());
        std::thread::spawn(move || {
            use orbit_win::sysbar;
            while let Ok(step) = rx.recv() {
                let Some(v) = sysbar::volume() else { continue };
                if step == 0 {
                    sysbar::set_mute(!v.muted);
                } else {
                    let level = (v.level as i32 + step * 2).clamp(0, 100) as u32;
                    sysbar::set_volume(level);
                    if v.muted && step > 0 {
                        sysbar::set_mute(false);
                    }
                }
                let now = sysbar::volume().unwrap_or(v);
                if let Ok(p) = osd.lock() {
                    let _ = p.send_event(Ev::BarOsd(now.level, now.muted));
                }
            }
        });
        let tap = std::sync::Mutex::new(self.proxy.clone());
        let vol = std::sync::Mutex::new(tx);
        orbit_win::kbhook::start(move |k| match k {
            orbit_win::kbhook::Key::WinTap => {
                if let Ok(p) = tap.lock() {
                    let _ = p.send_event(Ev::WinTap);
                }
            }
            orbit_win::kbhook::Key::Volume(step) => {
                if let Ok(t) = vol.lock() {
                    let _ = t.send(step);
                }
            }
        });
    }

    /// What the keyboard hook takes over right now: nothing while the bar is off or a full screen app owns the screen (Windows'
    /// own Start and volume pop-up are the right thing there).
    fn bar_keys(&self, full: bool) {
        let on = self.bar_cfg.enabled && !self.bars.is_empty() && !full;
        orbit_win::kbhook::set(on && self.bar_cfg.win_key, on && self.bar_cfg.volume_keys);
    }

    /// A tap on the Windows key: Orbit's Start opens from the bar (in keyboard mode, so arrows, Enter and Esc work); a second tap
    /// closes it.
    fn win_tap(&mut self) {
        if !self.bar_cfg.enabled || self.bars.is_empty() {
            return;
        }
        if self.bar_nav {
            self.bar_nav_stop();
            return;
        }
        self.sys.refresh_start_apps();
        self.bar_nav_start();
        if self.bar_nav {
            if let Some(b) = self.bar_mut(self.bar_nav_id) {
                b.emit("bar-start-open", &Value::Null);
            }
        }
    }

    /// The island reaches down to where a window is opening (Chat and Find open on the main screen). Returns what the window needs
    /// to grow out of it: how wide the island is and its colour.
    fn island_launch(&mut self, kind: &str) -> Value {
        let ink = if self.bar_cfg.theme == orbit_core::bar::BarTheme::White {
            "#fbfbfc"
        } else {
            "#08080a"
        };
        let from = self.main_bar().map(|b| {
            b.launch(kind);
            b.compact_w()
        });
        let still = self.bar_cfg.motion == orbit_core::bar::BarMotion::Off;
        json!({ "from": from.unwrap_or(100.0), "ink": ink, "still": still })
    }

    /// Closes the Find window. Out of the island it shrinks back into it first (the page has 200 ms for that), then hides.
    fn find_leave(&mut self) {
        let live = self.island_live();
        let Some(w) = self.find_win.as_mut() else {
            return;
        };
        let still = self.bar_cfg.motion == orbit_core::bar::BarMotion::Off;
        if !live || still || !w.is_visible() {
            w.hide();
            return;
        }
        if self.find_leaving {
            return;
        }
        self.find_leaving = true;
        let from = self.main_bar().map(|b| {
            b.receive();
            b.compact_w()
        });
        if let Some(w) = self.find_win.as_mut() {
            w.emit("win-leave", &json!({ "to": from.unwrap_or(100.0) }));
        }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(210));
            let _ = proxy.send_event(Ev::FindHide);
        });
    }

    fn bar_mut(&mut self, id: u32) -> Option<&mut bar_win::BarWin> {
        self.bars.iter_mut().find(|b| b.id() == id)
    }

    /// The bar on the main screen, where Chat, Find and the voice come out of the island.
    pub(crate) fn main_bar(&mut self) -> Option<&mut bar_win::BarWin> {
        self.bars.iter_mut().find(|b| b.mon().primary)
    }

    /// The bar the keyboard drives: the one on the screen the pointer is on, else the main one, else the first.
    fn pointer_bar_id(&self) -> Option<u32> {
        let (x, y) = screen::cursor();
        self.bars
            .iter()
            .find(|b| b.mon().contains(x, y))
            .or_else(|| self.bars.iter().find(|b| b.mon().primary))
            .or(self.bars.first())
            .map(|b| b.id())
    }

    /// One bar per screen the settings ask for (`orbit_core::screens`): as screens come and go, change size or scale, or the
    /// pointer moves to another one, bars are kept, moved, made or closed. A closed bar gives its strip back and frees its page and
    /// window; every page shares the one WebView2 environment.
    fn bar_sync(&mut self) {
        use orbit_core::screens;
        let always = self.bar_cfg.mode == orbit_core::bar::BarMode::Always;
        let keep = self.bars.iter().find(|b| b.is_busy()).map(|b| b.mon());
        let want = screens::targets(
            &screen::monitors(),
            self.bar_cfg.screens,
            always,
            screen::cursor(),
            keep,
        );
        let now: Vec<_> = self.bars.iter().map(|b| b.mon()).collect();
        if now == want {
            return;
        }
        let (reuse, _) = screens::assign(&now, &want);
        let mut old: Vec<Option<bar_win::BarWin>> = std::mem::take(&mut self.bars)
            .into_iter()
            .map(Some)
            .collect();
        for (m, r) in want.into_iter().zip(reuse) {
            let bar = match r.and_then(|i| old[i].take()) {
                Some(mut b) => {
                    b.set_monitor(m);
                    b
                }
                None => {
                    self.bar_next_id += 1;
                    let mut b = bar_win::BarWin::new(
                        self.proxy.clone(),
                        &mut self.web,
                        self.bar_slots.clone(),
                        self.bar_next_id,
                        m,
                    );
                    b.set_theme(self.theme);
                    b.apply(&self.bar_cfg);
                    b
                }
            };
            self.bars.push(bar);
        }
        drop(old);
        if self.bar_nav && self.bar_mut(self.bar_nav_id).is_none() {
            self.bar_nav_stop();
        }
    }

    // ---- Orbit Find ---------------------------------------------------------------------------

    /// The Find shortcut follows the Find settings: bound while Orbit Find is on, free otherwise.
    pub(crate) fn rebind_find(&mut self) {
        let cfg = self.find.config();
        if cfg.enabled {
            let err = self.bind_key("find", &cfg.shortcut, Target::Find);
            if !err.is_empty() {
                eprintln!("Shortcut unavailable: {}", cfg.shortcut);
            }
        } else {
            self.unbind_key("find");
        }
    }

    fn toggle_find(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if !self.find.enabled() {
            // Switched off: the window explains and points at Settings.
        }
        if self.find_win.is_none() {
            let cfg = self.shared.store.load_settings();
            let dark = self
                .dark(&cfg)
                .unwrap_or_else(orbit_win::theme::apps_use_dark);
            self.find_win = Some(find_win::FindWin::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                dark,
            ));
        }
        let live = self.island_live();
        let Some(w) = self.find_win.as_mut() else {
            return;
        };
        if w.is_visible() && !self.find_leaving {
            self.find_leave();
            return;
        }
        self.find_leaving = false;
        if live {
            w.place_under_island();
        } else {
            w.place();
        }
        w.show();
        w.emit("find-focus", &Value::Null);
        if live {
            let enter = self.island_launch("find");
            if let Some(w) = self.find_win.as_mut() {
                w.emit("win-enter", &enter);
            }
        }
    }

    /// A spoken file request: open the Find window with the words already searching. The transcript is the user's own words;
    /// nothing from any file is involved, and the answer read aloud (if on) is a count only, never a file name.
    pub(crate) fn find_voice(&mut self, target: &EventLoopWindowTarget<Ev>, text: String) {
        if self.find_win.is_none() {
            let cfg = self.shared.store.load_settings();
            let dark = self
                .dark(&cfg)
                .unwrap_or_else(orbit_win::theme::apps_use_dark);
            self.find_win = Some(find_win::FindWin::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                dark,
            ));
        }
        let live = self.island_live();
        let Some(w) = self.find_win.as_mut() else {
            return;
        };
        let fresh = !w.is_visible() || self.find_leaving;
        self.find_leaving = false;
        if live {
            w.place_under_island();
        } else {
            w.place();
        }
        w.show();
        w.emit("find-focus", &json!({"query": text}));
        if fresh && live {
            let enter = self.island_launch("find");
            if let Some(w) = self.find_win.as_mut() {
                w.emit("win-enter", &enter);
            }
        }
        self.find_voice_pending = self.find.config().speak_results;
    }

    /// What the Find window needs to decide what to show before the first search.
    fn find_info(&self) -> Value {
        let c = self.find.config();
        json!({"enabled": c.enabled, "folders": 1})
    }

    fn find_status_push(&mut self) {
        let status = self.find.status();
        if let Some(s) = self.settings.as_ref() {
            s.emit("find-status", &status);
        }
        let info = self.find_info();
        if let Some(w) = self.find_win.as_mut() {
            w.emit("find-status", &info);
        }
    }

    /// Creates, lays out, shows or removes the Orbit Bar to match its config.
    fn bar_apply(&mut self, _target: &EventLoopWindowTarget<Ev>) {
        self.bar_on.store(self.bar_cfg.enabled, Ordering::SeqCst);
        self.tray_bar.set_text(orbit_core::i18n::tr(
            self.ui_lang,
            if self.bar_cfg.enabled {
                "Hide Orbit Bar"
            } else {
                "Show Orbit Bar"
            },
            &[],
        ));
        if let Some(s) = self.settings.as_ref() {
            s.emit(
                "bar-config",
                &serde_json::to_value(&self.bar_cfg).unwrap_or(Value::Null),
            );
        }
        let always = self.bar_cfg.enabled && self.bar_cfg.mode == orbit_core::bar::BarMode::Always;
        self.bar_always.store(always, Ordering::SeqCst);
        self.bar_fluid.store(
            self.bar_cfg.enabled && self.bar_cfg.island == orbit_core::bar::IslandStyle::Fluid,
            Ordering::SeqCst,
        );
        self.bar_hover_open
            .store(self.bar_cfg.open_on_hover, Ordering::SeqCst);
        self.bar_fold.store(self.bar_cfg.fold_ms, Ordering::SeqCst);
        let has = |m: &str| self.bar_cfg.modules.iter().any(|x| x == m);
        self.sys.set_cfg(bar_sys::SysCfg {
            pinned: self.bar_cfg.pinned.clone(),
            modules: self.bar_cfg.modules.clone(),
            clip_on: self.bar_cfg.clipboard_history && has("clipboard"),
            notifications: self.bar_cfg.system_notifications,
            hide_toasts: self.bar_cfg.hide_toasts,
            dir: self.shared.store.dir.clone(),
            pill_events: self.bar_cfg.pill_events,
            pill_calendar: self.bar_cfg.pill_calendar.clone(),
            pill_downloads: self.bar_cfg.pill_downloads,
        });
        // The Windows taskbar hides while the bar is on and set to replace it, and comes back otherwise (also after a crash).
        bar_sys::sync_taskbar(
            &self.shared.store.dir,
            self.bar_cfg.enabled && self.bar_cfg.hide_taskbar,
        );
        // The Windows key and the volume keys go to the bar while it is on (the hook is installed the first time it is needed).
        if self.bar_cfg.enabled && (self.bar_cfg.win_key || self.bar_cfg.volume_keys) {
            self.start_key_hook();
        }
        self.bar_keys(false);
        // A crash while Windows' pop-ups were off is undone here too; while the bar is on, the system thread decides.
        if !(self.bar_cfg.enabled && self.bar_cfg.system_notifications && self.bar_cfg.hide_toasts)
        {
            bar_sys::sync_toasts(&self.shared.store.dir, false);
        }
        // The shortcut that opens the bar for the keyboard follows the bar: bound while it is on.
        if self.bar_cfg.enabled {
            let accel = self.bar_cfg.shortcut.clone();
            if !self.bind_key("bar", &accel, Target::BarKey).is_empty() {
                eprintln!("Shortcut unavailable: {accel}");
            }
        } else {
            self.bar_nav_stop();
            self.unbind_key("bar");
        }
        if !self.bar_cfg.enabled {
            for b in self.bars.iter_mut() {
                b.remove();
            }
            return;
        }
        if self.bars.is_empty() {
            // Orbit's Start has its list ready before the first tap on the Windows key.
            self.sys.refresh_start_apps();
        }
        for b in self.bars.iter_mut() {
            b.apply(&self.bar_cfg);
        }
        self.bar_sync();
    }

    /// Right click on a taskbar icon: pin the program to the bar, or take it off.
    fn bar_toggle_pin(&mut self, key: &str) {
        let Some(item) = self.sys.apps().into_iter().find(|i| i.key == key) else {
            return;
        };
        if item.pinned {
            self.bar_cfg.pinned.retain(|p| p.path.to_lowercase() != key);
        } else if !item.exe.is_empty() {
            self.bar_cfg.pinned.push(orbit_core::bar::Pinned {
                name: item.name,
                path: item.exe,
            });
            self.bar_cfg = self.bar_cfg.clone().normalized();
        } else {
            return;
        }
        self.bar_save();
        let _ = self.proxy.send_event(Ev::BarApply);
    }

    /// The bar's shortcut: open it for the keyboard, or leave keyboard mode.
    fn bar_nav_toggle(&mut self) {
        if self.bar_nav {
            self.bar_nav_stop();
        } else {
            self.bar_nav_start();
        }
    }

    /// Keyboard mode: the bar opens and the arrow keys, Enter and Esc drive it. They are global shortcuts only while this lasts, and
    /// are given back the moment it ends (Esc, Enter on a button that closes it, the bar closing, or the shortcut again).
    fn bar_nav_start(&mut self) {
        let Some(id) = self.pointer_bar_id().filter(|_| self.bar_cfg.enabled) else {
            return;
        };
        self.bar_nav = true;
        self.bar_nav_id = id;
        if let Some(b) = self.bar_mut(id) {
            b.hold(true);
            b.click_open();
        }
        for (role, key, k) in [
            ("bar-left", "Left", BarNavKey::Left),
            ("bar-right", "Right", BarNavKey::Right),
            ("bar-up", "Up", BarNavKey::Up),
            ("bar-down", "Down", BarNavKey::Down),
            ("bar-enter", "Enter", BarNavKey::Enter),
            ("bar-esc", "Escape", BarNavKey::Esc),
        ] {
            let _ = self.bind_key(role, key, Target::BarNav(k));
        }
        if let Some(b) = self.bar_mut(id) {
            b.emit("bar-nav", &json!({"on": true}));
        }
    }

    fn bar_nav_stop(&mut self) {
        if !self.bar_nav {
            return;
        }
        self.bar_nav = false;
        for role in [
            "bar-left",
            "bar-right",
            "bar-up",
            "bar-down",
            "bar-enter",
            "bar-esc",
        ] {
            self.unbind_key(role);
        }
        if let Some(b) = self.bar_mut(self.bar_nav_id) {
            b.hold(false);
            b.emit("bar-nav", &json!({"on": false}));
        }
    }

    fn bar_nav_key(&mut self, k: BarNavKey) {
        let key = match k {
            BarNavKey::Left => "left",
            BarNavKey::Right => "right",
            BarNavKey::Up => "up",
            BarNavKey::Down => "down",
            BarNavKey::Enter => "enter",
            BarNavKey::Esc => "esc",
        };
        if let Some(b) = self.bar_mut(self.bar_nav_id) {
            b.emit("bar-nav-key", &json!({ "key": key }));
        }
    }

    /// Opens the chat window (and does not close it if it is already open).
    fn open_chat(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if self.chat.is_none() {
            let cfg = self.shared.store.load_settings();
            let dark = self
                .dark(&cfg)
                .unwrap_or_else(orbit_win::theme::apps_use_dark);
            self.chat = Some(chat_win::ChatWin::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                dark,
            ));
        }
        let live = self.island_live();
        let Some(c) = self.chat.as_mut() else { return };
        let mut fresh = false;
        if !c.is_open() {
            if !c.is_visible() {
                fresh = true;
                if live {
                    c.place_under_island();
                } else {
                    c.place();
                }
            }
            c.show();
        }
        c.emit("chat-focus", &Value::Null);
        if fresh && live {
            let enter = self.island_launch("chat");
            if let Some(c) = self.chat.as_mut() {
                c.emit("win-enter", &enter);
            }
        }
    }

    /// Files dragged over the bar light it up; dropped, they open the chat with the files attached, ready to ask about.
    fn bar_drop(&mut self, target: &EventLoopWindowTarget<Ev>, bar: u32, ev: bar_win::DropEv) {
        use bar_win::DropEv;
        match ev {
            DropEv::Enter(n) => {
                if let Some(b) = self.bar_mut(bar) {
                    b.emit("bar-drag", &json!({"on": true, "count": n}));
                }
            }
            DropEv::Leave => {
                if let Some(b) = self.bar_mut(bar) {
                    b.emit("bar-drag", &json!({"on": false}));
                }
            }
            DropEv::Drop(paths) => {
                if let Some(b) = self.bar_mut(bar) {
                    b.emit("bar-drag", &json!({"on": false, "dropped": true}));
                }
                if paths.is_empty() {
                    return;
                }
                self.open_chat(target);
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let files = bar_sys::read_dropped(&paths);
                    let _ = proxy.send_event(Ev::Chat("chat-files", Value::Array(files)));
                });
            }
        }
    }

    /// Safe mode: the bar goes off (and stays off until it is switched on again), its shortcut is freed, and the Windows taskbar gets
    /// back the setting it had before the bar changed it.
    fn bar_safe(&mut self, target: &EventLoopWindowTarget<Ev>) {
        self.bar_cfg.enabled = false;
        self.bar_save();
        self.bar_apply(target);
        bar_sys::sync_taskbar(&self.shared.store.dir, false);
        bar_sys::sync_toasts(&self.shared.store.dir, false);
    }

    fn bar_save(&self) {
        let _ = std::fs::write(
            self.shared.store.dir.join("bar.json"),
            self.bar_cfg.to_json(),
        );
    }

    /// A message from the page of bar `bar`.
    fn bar_ipc(&mut self, bar: u32, msg: &Value) {
        let ch = msg["ch"].as_str().unwrap_or("");
        match ch {
            "bar-info" => {
                if let (Some(id), Some(b)) =
                    (msg["id"].as_u64(), self.bars.iter().find(|b| b.id() == bar))
                {
                    b.resolve(
                        id,
                        &serde_json::to_value(&self.bar_cfg).unwrap_or(Value::Null),
                    );
                }
            }
            "bar-rect" => {
                // The page placed the bar and its pill (logical pixels); keep it in a sensible range.
                let pair =
                    |v: &Value| -> Option<(f64, f64)> { Some((v[0].as_f64()?, v[1].as_f64()?)) };
                let g = &msg["a"][0];
                if let (Some(open), Some(compact), Some(trigger)) =
                    (pair(&g["open"]), pair(&g["compact"]), pair(&g["trigger"]))
                {
                    let ok = |(l, w): (f64, f64), min_w: f64, max_w: f64| {
                        (0.0..=8000.0).contains(&l) && (min_w..=max_w).contains(&w)
                    };
                    let compact_h = g["compactH"].as_f64().unwrap_or(26.0).clamp(20.0, 120.0);
                    if ok(open, 80.0, 2000.0) && ok(compact, 20.0, 600.0) && ok(trigger, 4.0, 600.0)
                    {
                        if let Some(b) = self.bar_mut(bar) {
                            b.set_geom(bar_win::Geom {
                                open,
                                compact,
                                compact_h,
                                trigger,
                            });
                        }
                    }
                }
            }
            "bar-settled" => {
                if let Some(b) = self.bar_mut(bar) {
                    b.settled();
                }
            }
            "bar-interact" => {
                // A click inside the open bar: a bar the pointer opened now folds like a clicked one.
                if let Some(b) = self.bar_mut(bar) {
                    b.interact();
                }
            }
            "bar-click-open" => {
                // A click on the compact pill: the hover thread owns the hover state, so it opens the bar.
                if let Some(b) = self.bar_mut(bar) {
                    b.click_open();
                }
            }
            "bar-panel" => {
                // A drop-down panel opened or closed under the bar: the window grows to hold it.
                let h = msg["a"][0].as_f64().unwrap_or(0.0).clamp(0.0, 420.0);
                // Where the card sits across the screen (logical pixels), so only the card takes clicks, not the empty strip beside it.
                let left = msg["a"][1].as_f64().unwrap_or(0.0);
                let width = msg["a"][2].as_f64().unwrap_or(0.0).clamp(0.0, 2000.0);
                if let Some(b) = self.bar_mut(bar) {
                    b.set_panel(h, left, width);
                }
            }
            "bar-app" => {
                let (Some(key), Some(act)) = (msg["a"][0].as_str(), msg["a"][1].as_str()) else {
                    return;
                };
                let (key, sys) = (key.to_string(), self.sys.clone());
                match act {
                    "click" => {
                        // A pinned app that is not running starts: the island shows it opening.
                        let cold = sys
                            .apps()
                            .iter()
                            .any(|i| i.key == key && i.windows.is_empty());
                        if cold {
                            if let Some(b) = self.bar_mut(bar) {
                                b.app_launch(orbit_core::launch::LAUNCH_WAIT_MS + 1500);
                            }
                        }
                        std::thread::spawn(move || sys.app_click(&key));
                    }
                    "middle" => {
                        std::thread::spawn(move || sys.app_middle(&key));
                    }
                    "pin" => self.bar_toggle_pin(&key),
                    _ => {}
                }
            }
            "bar-pin-order" => {
                if let Some(list) = msg["a"][0].as_array() {
                    let keys: Vec<String> = list
                        .iter()
                        .filter_map(|k| k.as_str().map(String::from))
                        .collect();
                    self.bar_cfg.pinned =
                        orbit_core::bar::reorder_pins(&self.bar_cfg.pinned, &keys);
                    self.bar_save();
                    let _ = self.proxy.send_event(Ev::BarApply);
                }
            }
            "bar-timer" => {
                if let Some(on) = msg["a"][0].as_bool() {
                    self.sys.set_timer(on);
                }
            }
            "bar-notice" => {
                if let (Some(act), Some(tid)) = (msg["a"][0].as_str(), msg["a"][1].as_u64()) {
                    if matches!(act, "open" | "dismiss") {
                        let (act, sys) = (act.to_string(), self.sys.clone());
                        std::thread::spawn(move || sys.toast_act(&act, tid as u32));
                    }
                }
            }
            "bar-app-window" => {
                if let Some(h) = msg["a"][0].as_i64() {
                    let sys = self.sys.clone();
                    std::thread::spawn(move || sys.app_window(h));
                }
            }
            "bar-start" => {
                // Windows' own Start (the link at the bottom of Orbit's). It is sent as an injected key, which the hook lets through.
                self.bar_nav_stop();
                std::thread::spawn(orbit_win::sysbar::open_start);
            }
            "bar-start-refresh" => self.sys.refresh_start_apps(),
            "bar-start-app" => {
                if let Some(id) = msg["a"][0].as_str() {
                    if let Some(b) = self.bar_mut(bar) {
                        b.app_launch(orbit_core::launch::LAUNCH_WAIT_MS + 1500);
                    }
                    if self.sys.start_app(id) {
                        self.bar_nav_stop();
                    }
                }
            }
            "bar-volume" => {
                if let Some(l) = msg["a"][0].as_u64() {
                    std::thread::spawn(move || orbit_win::sysbar::set_volume(l.min(100) as u32));
                }
            }
            "bar-mute" => {
                if let Some(on) = msg["a"][0].as_bool() {
                    std::thread::spawn(move || orbit_win::sysbar::set_mute(on));
                }
            }
            "bar-wifi" => {
                orbit_win::sysbar::open_settings("network-wifi");
            }
            "bar-battery" => {
                orbit_win::sysbar::open_settings("batterysaver");
            }
            "bar-sound" => {
                orbit_win::sysbar::open_settings("sound");
            }
            "bar-media" => {
                let act = msg["a"][0].as_str().unwrap_or("").to_string();
                let seek_ms = msg["a"][1].as_u64();
                std::thread::spawn(move || match act.as_str() {
                    "prev" => orbit_win::media::previous(),
                    "next" => orbit_win::media::next(),
                    "toggle" => orbit_win::media::play_pause(),
                    "seek" => {
                        if let Some(ms) = seek_ms {
                            orbit_win::media::seek(ms);
                        }
                    }
                    _ => {}
                });
            }
            "bar-toggle" => {
                let name = msg["a"][0].as_str().unwrap_or("").to_string();
                match name.as_str() {
                    "screenshot" | "ocr" => {
                        let _ = self.proxy.send_event(Ev::ScreenTool(name, None));
                    }
                    _ => {
                        let sys = self.sys.clone();
                        std::thread::spawn(move || {
                            match name.as_str() {
                                "dark" => {
                                    orbit_win::sysbar::set_dark_mode(!orbit_win::sysbar::dark_mode())
                                }
                                // While Orbit hides Windows' pop-ups, "do not disturb" silences the island instead.
                                "dnd" if sys.toasts_hidden() => {
                                    sys.toggle_muted();
                                }
                                "dnd" => orbit_win::sysbar::set_notifications(
                                    !orbit_win::sysbar::notifications_on(),
                                ),
                                "mute" => {
                                    let muted =
                                        orbit_win::sysbar::volume().is_some_and(|v| v.muted);
                                    orbit_win::sysbar::set_mute(!muted);
                                }
                                _ => {}
                            }
                            sys.resend();
                        });
                    }
                }
            }
            "bar-clip" => {
                let act = msg["a"][0].as_str().unwrap_or("");
                let id = msg["a"][1].as_u64().unwrap_or(0);
                match act {
                    "copy" => {
                        if let Some(text) = self.sys.clip_text(id) {
                            std::thread::spawn(move || {
                                orbit_win::clipboard::set_text(&text);
                            });
                        }
                    }
                    "pin" => self.sys.clip_pin(id),
                    "clear" => self.sys.clip_clear(),
                    _ => {}
                }
            }
            "bar-timer-done" => {
                std::thread::spawn(orbit_win::sysbar::beep);
            }
            "bar-net-refresh" => self.sys.net_refresh(),
            "bar-radio" => {
                if let (Some(kind), Some(on)) = (msg["a"][0].as_str(), msg["a"][1].as_bool()) {
                    self.sys.set_radio(kind, on);
                }
            }
            "bar-wifi-connect" => {
                if let Some(ssid) = msg["a"][0]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 64)
                {
                    self.sys.wifi_connect(ssid);
                }
            }
            "bar-bluetooth" => {
                orbit_win::sysbar::open_settings("bluetooth");
            }
            "bar-nav-end" => self.bar_nav_stop(),
            "bar-find" => {
                let _ = self.proxy.send_event(Ev::ToggleFind);
            }
            "bar-chat" => {
                let _ = self.proxy.send_event(Ev::ToggleChat);
            }
            "bar-settings" => {
                let _ = self.proxy.send_event(Ev::OpenSettings);
            }
            _ => {}
        }
    }

    fn find_ipc(&mut self, msg: &Value) {
        let ch = msg["ch"].as_str().unwrap_or("");
        let a = &msg["a"];
        let id = msg["id"].as_u64();
        let reply = |app: &Self, v: Value| {
            if let (Some(id), Some(w)) = (id, app.find_win.as_ref()) {
                w.resolve(id, &v);
            }
        };
        match ch {
            "find-info" => reply(self, self.find_info()),
            "find-search" => {
                if let (Some(n), Some(text)) = (a[0].as_u64(), a[1].as_str()) {
                    if text.len() <= 500 {
                        self.find.search(n, text.to_string());
                    }
                }
            }
            "find-open" => {
                if let Some(file) = a[0].as_i64() {
                    let r = self.find.open(
                        file,
                        a[1].as_bool().unwrap_or(false),
                        a[2].as_bool().unwrap_or(false),
                    );
                    reply(self, r);
                }
            }
            "find-reveal" => {
                if let Some(file) = a[0].as_i64() {
                    let r = self.find.reveal(file);
                    reply(self, r);
                }
            }
            "find-copy" => {
                if let Some(file) = a[0].as_i64() {
                    let ok = self.find.copy_path(file);
                    reply(self, json!({"ok": ok}));
                }
            }
            "find-thumb" => {
                if let (Some(file), Some(rid)) = (a[0].as_i64(), id) {
                    self.find.thumbnail_async(file, rid);
                }
            }
            "find-preview" => {
                if let (Some(file), Some(rid)) = (a[0].as_i64(), id) {
                    self.find.preview_async(file, rid);
                }
            }
            "find-close" => self.find_leave(),
            "find-settings" => {
                if let Some(w) = self.find_win.as_ref() {
                    w.hide();
                }
                let _ = self.proxy.send_event(Ev::OpenSettings);
            }
            _ => {}
        }
    }

    fn chat_ipc(&mut self, target: &EventLoopWindowTarget<Ev>, msg: &Value) {
        let ch = msg["ch"].as_str().unwrap_or("");
        let a = &msg["a"];
        match ch {
            "chat-info" => {
                if let (Some(id), Some(c)) = (msg["id"].as_u64(), self.chat.as_ref()) {
                    c.resolve(id, &pipeline::chat_info(&self.shared.store));
                }
            }
            "chat-send" => {
                let Some(id) = a[0].as_u64() else { return };
                match orbit_core::chat::parse_chat(&a[1]) {
                    None => {
                        if let Some(c) = self.chat.as_mut() {
                            c.emit(
                                "chat-error",
                                &json!({"id": id, "message": "That message cannot be sent."}),
                            );
                        }
                    }
                    Some(messages) => {
                        let shared = self.shared.clone();
                        self.rt.spawn(pipeline::run_chat(shared, id, messages));
                    }
                }
            }
            "chat-stop" => self.shared.stop_chat(),
            "chat-copy" => {
                if let Some(t) = a[0].as_str().filter(|t| t.len() <= 200_000) {
                    clipboard::set_text(t);
                }
            }
            "chat-close" => {
                self.cancel_dictation(); // a recording must not go on behind a hidden window
                if let Some(c) = self.chat.as_ref() {
                    c.hide();
                }
            }
            "chat-settings" => {
                let _ = self.proxy.send_event(Ev::OpenSettings);
            }
            // The microphone button: a click starts and a second click stops it.
            "chat-dictate" => {
                if !self.start_dictation(target) {
                    if let Some(c) = self.chat.as_mut() {
                        c.emit("chat-dictation", &json!({"kind": "error", "message": "The microphone is busy. Try again in a moment."}));
                    }
                }
            }
            "chat-dictate-stop" => self.stop_dictation(),
            "chat-dictate-cancel" => self.cancel_dictation(),
            _ => {}
        }
    }

    // ---- settings window and theme --------------------------------------------------------------

    fn dark(&self, cfg: &orbit_core::settings::Settings) -> Option<bool> {
        use orbit_core::settings::Theme;
        match cfg.theme {
            Theme::System => None,
            Theme::Light => Some(false),
            Theme::Dark => Some(true),
        }
    }

    /// The theme setting makes `prefers-color-scheme` follow the choice in every window.
    pub(crate) fn apply_theme(&mut self, cfg: &orbit_core::settings::Settings) {
        let t = match self.dark(cfg) {
            None => wry::Theme::Auto,
            Some(false) => wry::Theme::Light,
            Some(true) => wry::Theme::Dark,
        };
        for o in [self.ring.as_ref(), self.card.as_ref()]
            .into_iter()
            .flatten()
        {
            let _ = o.view.set_theme(t);
        }
        let dark = self
            .dark(cfg)
            .unwrap_or_else(orbit_win::theme::apps_use_dark);
        if let Some(s) = self.settings.as_ref() {
            s.set_theme(t, dark);
        }
        if let Some(c) = self.chat.as_ref() {
            c.set_theme(dark);
        }
        for b in self.bars.iter() {
            b.set_theme(t);
        }
        if let Some(f) = self.find_win.as_ref() {
            f.set_theme(dark);
        }
        self.theme = t;
    }

    /// After the interface language changes: new tray menu texts, and every cached window is rebuilt so it re-reads its strings.
    fn refresh_ui(&mut self, target: &EventLoopWindowTarget<Ev>) {
        let next = current_ui(&self.shared.store);
        if next == self.ui_lang {
            return;
        }
        self.ui_lang = next;
        overlay::set_ui_lang(next);
        self.tray_chat
            .set_text(orbit_core::i18n::tr(next, "Open chat", &[]));
        self.tray_find
            .set_text(orbit_core::i18n::tr(next, "Find files", &[]));
        self.tray_translate
            .set_text(orbit_core::i18n::tr(next, "Translate and read aloud", &[]));
        self.tray_stop
            .set_text(orbit_core::i18n::tr(next, "Stop speaking", &[]));
        self.tray_tutorial
            .set_text(orbit_core::i18n::tr(next, "Show tutorial", &[]));
        self.tray_settings
            .set_text(orbit_core::i18n::tr(next, "Settings...", &[]));
        self.tray_quit
            .set_text(orbit_core::i18n::tr(next, "Quit Orbit", &[]));
        self.tray_bar_safe.set_text(orbit_core::i18n::tr(
            next,
            "Orbit Bar safe mode (restore the taskbar)",
            &[],
        ));
        self.tray_bar.set_text(orbit_core::i18n::tr(
            next,
            if self.bar_cfg.enabled {
                "Hide Orbit Bar"
            } else {
                "Show Orbit Bar"
            },
            &[],
        ));
        self.ring_hide();
        self.close_popup();
        self.rs.style = None;
        self.ring = None;
        self.card = None;
        self.flash = None;
        let reopen = self.settings.take().is_some();
        self.warm_up(target);
        if reopen {
            self.open_settings(target);
        }
    }

    fn open_settings(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if let Some(s) = self.settings.as_ref() {
            s.show();
            return;
        }
        let cfg = self.shared.store.load_settings();
        let dark = self
            .dark(&cfg)
            .unwrap_or_else(orbit_win::theme::apps_use_dark);
        let s = settings_win::SettingsWin::new(target, self.proxy.clone(), &mut self.web, dark);
        s.set_theme(self.theme, dark);
        self.settings = Some(s);
    }

    // ---- ticks ---------------------------------------------------------------------------------

    fn tick(&mut self, target: &EventLoopWindowTarget<Ev>) {
        let now = Instant::now();
        self.speech_tick(now);
        self.voice_tick(target, now);
        self.region_tick(now);
        self.agent_tick(now);
        if self.flash_hide.is_some_and(|t| now >= t) {
            self.flash_hide = None;
            if let Some(f) = self.flash.as_mut() {
                f.hide();
            }
            self.update_ticking();
        }
        if self.ring_open() {
            if self.rs.hide_at.is_some_and(|t| now >= t) {
                self.ring_hide();
            } else {
                self.ring_follow();
            }
        }
        if self.card.as_ref().is_some_and(|c| c.visible) {
            if self.cs.close_at.is_some_and(|t| now >= t) {
                self.close_popup();
            } else if self.cs.following {
                self.card_place(self.cs.cur_height);
            }
        }
    }
}

/// The interface language: the saved choice, or the Windows language when it is "system".
fn current_ui(store: &store::Store) -> orbit_core::i18n::UiLang {
    orbit_core::i18n::resolve_ui_lang(
        &store.load_settings().ui_language,
        &orbit_win::theme::user_locale(),
    )
}

fn tray_icon() -> tray_icon::Icon {
    let dark = orbit_win::theme::taskbar_is_dark();
    let bytes: &[u8] = if dark {
        include_bytes!("../../../ui/assets/tray-white-32.png")
    } else {
        include_bytes!("../../../ui/assets/tray-black-32.png")
    };
    let img = image::load_from_memory(bytes).expect("tray png").to_rgba8();
    let (w, h) = img.dimensions();
    tray_icon::Icon::from_rgba(img.into_raw(), w, h).expect("tray icon")
}

/// `orbit --probe "text"`: runs Translate headless and prints the outcome (no text of the answer is logged beyond its length).
fn probe(text: &str) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let st = store::Store::new();
    let cfg = st.load_settings();
    let key = st.key("gemini");
    println!(
        "settings provider={:?} model={:?} key_found={}",
        cfg.provider,
        cfg.model,
        key.is_some()
    );
    let g = orbit_providers::gemini::Gemini::new(key, "gemini-flash-lite-latest");
    let req = orbit_core::prompts::build_request(
        "translate",
        text,
        &cfg.language,
        &[],
        &Default::default(),
    )
    .unwrap();
    let t = Instant::now();
    let mut n = 0;
    let mut cb = |s: &str| {
        n += 1;
        if n == 1 {
            println!("first chunk after {:?}", t.elapsed());
        }
        let _ = s;
    };
    let r = rt.block_on(orbit_providers::complete(
        &g,
        &req,
        &CancellationToken::new(),
        Some(&mut cb),
    ));
    match r {
        Ok(t2) => println!(
            "ok chars={} chunks={n} total={:?}",
            t2.chars().count(),
            t.elapsed()
        ),
        Err(e) => println!(
            "error kind={:?} message={:?} after {:?}",
            e.kind,
            e.message,
            t.elapsed()
        ),
    }
}

/// `orbit.exe --restore-taskbar`: gives the Windows taskbar back and turns the bar off, without starting Orbit. It works whatever
/// state Orbit is in, so it is the way out if the bar ever misbehaves. With `--force` the taskbar is set to stay visible even when
/// Orbit has no record of having changed it.
fn restore_taskbar_cli(force: bool) {
    let dir = store::Store::new().dir;
    bar_sys::sync_taskbar(&dir, false);
    bar_sys::sync_toasts(&dir, false);
    orbit_win::sysbar::set_taskbar_shown(true);
    if force {
        orbit_win::sysbar::set_taskbar_autohide(false);
    }
    let path = dir.join("bar.json");
    let mut cfg =
        orbit_core::bar::BarConfig::from_json(&std::fs::read_to_string(&path).unwrap_or_default());
    cfg.enabled = false;
    let _ = std::fs::write(&path, cfg.to_json());
    let _ = std::fs::write(dir.join("bar-boot.json"), orbit_core::bar::starts_json(0));
    let lang = current_ui(&store::Store::new());
    orbit_win::dialog::info(
        "Orbit",
        &orbit_core::i18n::tr(
            lang,
            "The Windows taskbar is back and Orbit Bar is off.",
            &[],
        ),
        &orbit_core::i18n::tr(
            lang,
            "Turn Orbit Bar on again from Orbit's tray menu when you want it.",
            &[],
        ),
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // `orbit.exe --notify-probe <file>`: writes what Orbit sees of Windows notifications (the permission and how many there are,
    // never their text) to <file>, without starting Orbit.
    if args.get(1).map(String::as_str) == Some("--notify-probe") {
        let access = orbit_win::notify::access(false);
        let count = orbit_win::notify::current(|_| false).len();
        if let Some(file) = args.get(2) {
            let _ = std::fs::write(
                file,
                format!(
                    "access={access:?} count={count}
"
                ),
            );
        }
        return;
    }
    if args.iter().any(|a| a == "--restore-taskbar") {
        return restore_taskbar_cli(args.iter().any(|a| a == "--force"));
    }
    if args.get(1).map(String::as_str) == Some("--probe") {
        return probe(args.get(2).map(String::as_str).unwrap_or("Bonjour"));
    }
    if !orbit_win::instance::claim() {
        return; // a second launch opens Settings in the running instance once Settings exists
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let store = store::Store::new();
    let shared = Arc::new(Shared::new(proxy.clone(), store, Capture::new()));
    let ui_lang = current_ui(&shared.store);
    overlay::set_ui_lang(ui_lang);

    // Tray.
    let menu = tray_icon::menu::Menu::new();
    let tray_menu = menu.clone();
    let update_item = tray_icon::menu::MenuItem::new("Update", true, None);
    let update_id = update_item.id().clone();
    let chat_item =
        tray_icon::menu::MenuItem::new(orbit_core::i18n::tr(ui_lang, "Open chat", &[]), true, None);
    let find_item = tray_icon::menu::MenuItem::new(
        orbit_core::i18n::tr(ui_lang, "Find files", &[]),
        true,
        None,
    );
    let mut bar_cfg = orbit_core::bar::BarConfig::from_json(
        &std::fs::read_to_string(shared.store.dir.join("bar.json")).unwrap_or_default(),
    );
    // Safe start: `--safe`, or Shift held while Orbit starts, runs this session with the bar off (nothing is saved). And a crash
    // loop with the bar on (two starts in a row that die early) makes the next start safe on its own and keeps the bar off.
    if args.iter().any(|a| a == "--safe") || orbit_win::keys::is_down(0x10) {
        bar_cfg.enabled = false;
    } else if bar_cfg.enabled {
        let boot = shared.store.dir.join("bar-boot.json");
        let starts =
            orbit_core::bar::parse_starts(&std::fs::read_to_string(&boot).unwrap_or_default());
        let (safe, next) = orbit_core::bar::boot_guard(starts);
        let _ = std::fs::write(&boot, orbit_core::bar::starts_json(next));
        if safe {
            bar_cfg.enabled = false;
            let _ = std::fs::write(shared.store.dir.join("bar.json"), bar_cfg.to_json());
            bar_sys::sync_taskbar(&shared.store.dir, false);
            bar_sys::sync_toasts(&shared.store.dir, false);
            std::thread::spawn(move || {
                orbit_win::dialog::info(
                    "Orbit",
                    &orbit_core::i18n::tr(ui_lang, "Orbit started in safe mode.", &[]),
                    &orbit_core::i18n::tr(
                        ui_lang,
                        "Orbit Bar was switched off and the Windows taskbar was restored, because Orbit had stopped twice in a row while the bar was on. Turn the bar on again from Orbit's tray menu.",
                        &[],
                    ),
                );
            });
        } else {
            // Healthy once it has stayed up for a while.
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(30));
                let _ = std::fs::write(&boot, orbit_core::bar::starts_json(0));
            });
        }
    }
    let bar_item = tray_icon::menu::MenuItem::new(
        orbit_core::i18n::tr(ui_lang, "Show Orbit Bar", &[]),
        true,
        None,
    );
    let bar_safe_item = tray_icon::menu::MenuItem::new(
        orbit_core::i18n::tr(ui_lang, "Orbit Bar safe mode (restore the taskbar)", &[]),
        true,
        None,
    );
    let tutorial_item = tray_icon::menu::MenuItem::new(
        orbit_core::i18n::tr(ui_lang, "Show tutorial", &[]),
        true,
        None,
    );
    let settings_item = tray_icon::menu::MenuItem::new(
        orbit_core::i18n::tr(ui_lang, "Settings...", &[]),
        true,
        None,
    );
    let quit = tray_icon::menu::MenuItem::new(
        orbit_core::i18n::tr(ui_lang, "Quit Orbit", &[]),
        true,
        None,
    );
    let translate_item = tray_icon::menu::MenuItem::new(
        orbit_core::i18n::tr(ui_lang, "Translate and read aloud", &[]),
        true,
        None,
    );
    let stop_item = tray_icon::menu::MenuItem::new(
        orbit_core::i18n::tr(ui_lang, "Stop speaking", &[]),
        true,
        None,
    );
    let _ = menu.append(&chat_item);
    let _ = menu.append(&find_item);
    let _ = menu.append(&bar_item);
    let _ = menu.append(&bar_safe_item);
    let _ = menu.append(&settings_item);
    let _ = menu.append(&translate_item);
    let _ = menu.append(&tutorial_item);
    let _ = menu.append(&stop_item);
    let _ = menu.append(&quit);
    let translate_id = translate_item.id().clone();
    let stop_id = stop_item.id().clone();
    let quit_id = quit.id().clone();
    let settings_id = settings_item.id().clone();
    let chat_id = chat_item.id().clone();
    let find_id = find_item.id().clone();
    let bar_id = bar_item.id().clone();
    let bar_safe_id = bar_safe_item.id().clone();
    let tutorial_id = tutorial_item.id().clone();
    let tray = tray_icon::TrayIconBuilder::new()
        .with_tooltip("Orbit")
        .with_icon(tray_icon())
        .with_menu(Box::new(menu))
        .build()
        .expect("tray");
    let p = proxy.clone();
    tray_icon::menu::MenuEvent::set_event_handler(Some(move |e: tray_icon::menu::MenuEvent| {
        if e.id == update_id {
            let _ = p.send_event(Ev::UpdateOpen);
        } else if e.id == chat_id {
            let _ = p.send_event(Ev::ToggleChat);
        } else if e.id == find_id {
            let _ = p.send_event(Ev::ToggleFind);
        } else if e.id == bar_id {
            let _ = p.send_event(Ev::BarToggle);
        } else if e.id == bar_safe_id {
            let _ = p.send_event(Ev::BarSafe);
        } else if e.id == translate_id {
            let _ = p.send_event(Ev::SpeakKey(true));
        } else if e.id == stop_id {
            let _ = p.send_event(Ev::StopSpeaking);
        } else if e.id == tutorial_id {
            let _ = p.send_event(Ev::ShowTutorial);
        } else if e.id == settings_id {
            let _ = p.send_event(Ev::OpenSettings);
        } else if e.id == quit_id {
            let _ = p.send_event(Ev::Quit);
        }
    }));

    let p = proxy.clone();
    tray_icon::TrayIconEvent::set_event_handler(Some(move |e: tray_icon::TrayIconEvent| {
        if matches!(e, tray_icon::TrayIconEvent::DoubleClick { .. }) {
            let _ = p.send_event(Ev::OpenSettings);
        }
    }));

    // Hotkeys and ticks reach the loop as events.
    let p = proxy.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state == HotKeyState::Pressed {
            let _ = p.send_event(Ev::Hotkey(e.id));
        }
    }));
    let ticking = Arc::new(AtomicBool::new(false));
    {
        let (p, t) = (proxy.clone(), ticking.clone());
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(16));
            if t.load(Ordering::SeqCst) && p.send_event(Ev::Tick).is_err() {
                break;
            }
        });
    }

    let bar_on = Arc::new(AtomicBool::new(false));
    let bar_slots: bar_win::Slots = Default::default();
    let bar_always = Arc::new(AtomicBool::new(false));
    let bar_fluid = Arc::new(AtomicBool::new(false));
    let bar_hover_open = Arc::new(AtomicBool::new(false));
    let bar_fold = Arc::new(AtomicU32::new(orbit_core::bar::DEFAULT_FOLD_MS));
    let sys = bar_sys::Sys::new();
    bar_sys::spawn(sys.clone(), bar_on.clone(), proxy.clone());
    {
        let (p, on, slots, always) = (
            proxy.clone(),
            bar_on.clone(),
            bar_slots.clone(),
            bar_always.clone(),
        );
        let (fluid_on, hover_open, fold) =
            (bar_fluid.clone(), bar_hover_open.clone(), bar_fold.clone());
        // One thread for every bar: each bar keeps its own hover state, read against its own screen.
        std::thread::spawn(move || {
            use orbit_core::bar::{
                island_bounds, pill_zone, zone_for, Dwell, Step, Zone, WINDOW_H,
            };
            use orbit_core::island::{Fluid, FluidStep};
            let mut cpu = orbit_win::sysstats::CpuSampler::default();
            let mut state: HashMap<u32, (Dwell, Fluid)> = HashMap::new();
            let start = Instant::now();
            let mut slow = Instant::now()
                .checked_sub(Duration::from_secs(2))
                .unwrap_or_else(Instant::now);
            let mut full: Option<orbit_win::topbar::Rect> = None;
            loop {
                if !on.load(Ordering::SeqCst) {
                    state.clear();
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }
                std::thread::sleep(Duration::from_millis(30));
                // Twice a second: the readings, and which screen a full screen app or video owns.
                if slow.elapsed() >= Duration::from_millis(500) {
                    slow = Instant::now();
                    full = orbit_win::topbar::fullscreen_monitor();
                    let ev = Ev::BarStats(cpu.percent(), orbit_win::sysstats::ram_percent(), full);
                    if p.send_event(ev).is_err() {
                        break;
                    }
                }
                let (cx, cy) = screen::cursor();
                let blocked = orbit_win::topbar::button_down();
                let now = start.elapsed().as_millis() as u64;
                let mut steps: Vec<Ev> = Vec::new();
                let mut list = slots.lock().unwrap_or_else(|e| e.into_inner());
                state.retain(|id, _| list.iter().any(|s| s.id == *id));
                for s in list.iter_mut() {
                    let (dwell, fluid) = state
                        .entry(s.id)
                        .or_insert_with(|| (Dwell::default(), Fluid::new(false, 1500)));
                    let m = s.mon;
                    // A full screen app hides only the bar on its own screen.
                    let covered =
                        full.is_some_and(|r| (r.x, r.y, r.w, r.h) == (m.x, m.y, m.w, m.h));
                    if covered || always.load(Ordering::SeqCst) {
                        fluid.reset();
                        dwell.reset();
                        continue;
                    }
                    let (ax, ay, aw, scale) = (m.x as f64, m.y as f64, m.w as f64, m.scale);
                    let g = s.geom;
                    let center = ax + aw / 2.0;
                    let strip = (WINDOW_H + s.panel) * scale;
                    // Open, the bar is centred and only as wide as itself: leaving it in any direction leaves it.
                    let bar_zone = || {
                        let (bx, bwid) = if g.open.1 > 0.0 {
                            island_bounds(ax, aw, g.open.1, scale, center)
                        } else {
                            (ax, aw)
                        };
                        zone_for(cx, cy, bx, ay, bwid, strip)
                    };
                    if fluid_on.load(Ordering::SeqCst) {
                        dwell.reset();
                        fluid.open_on_hover = hover_open.load(Ordering::SeqCst);
                        fluid.fold_ms = fold.load(Ordering::SeqCst) as u64;
                        let rel_y = cy - ay;
                        // On the compact pill: its width as the page measured it, a few pixels around it, a little below it.
                        let (cl, cwid) = if g.compact.1 > 0.0 {
                            g.compact
                        } else {
                            (aw / scale / 2.0 - 50.0, 100.0)
                        };
                        let ch = if g.compact_h > 0.0 {
                            g.compact_h
                        } else {
                            orbit_core::bar::COMPACT_H
                        };
                        let over_pill = cx >= ax + (cl - 4.0) * scale
                            && cx <= ax + (cl + cwid + 4.0) * scale
                            && rel_y >= 0.0
                            && rel_y <= (ch + 6.0) * scale;
                        let over_bar = fluid.is_open() && bar_zone() != Zone::Away;
                        if std::mem::take(&mut s.interact) {
                            fluid.interacted();
                        }
                        let step = if std::mem::take(&mut s.click) {
                            fluid.force_open()
                        } else {
                            fluid.step(now, over_pill, over_bar, blocked, s.hold)
                        };
                        if step != FluidStep::None {
                            steps.push(Ev::BarFluid(s.id, step));
                        }
                        continue;
                    }
                    if fluid.is_open() {
                        // Switched back to Classic while the Fluid bar was open: close it once.
                        fluid.reset();
                        steps.push(Ev::BarFluid(s.id, FluidStep::Close));
                    }
                    let zone = if dwell.is_open() {
                        if s.hold {
                            // Driven from the keyboard: the pointer being elsewhere does not close it.
                            Zone::Strip
                        } else {
                            bar_zone()
                        }
                    } else {
                        // Closed, the bar opens only from the time on the compact pill: not from the top edge, nor from the corners.
                        pill_zone(cx, cy, ax, ay, g.trigger.0, g.trigger.1, scale)
                    };
                    let step = if std::mem::take(&mut s.click) {
                        // A click on the pill (or the keyboard shortcut): open at once.
                        dwell.force_open()
                    } else {
                        dwell.step(now, zone, blocked)
                    };
                    if step != Step::None {
                        steps.push(Ev::BarStep(s.id, step));
                    }
                }
                drop(list);
                if steps.into_iter().any(|ev| p.send_event(ev).is_err()) {
                    break;
                }
            }
        });
    }

    let find = find_rt::FindRt::new(&shared.store.dir, proxy.clone(), rt.handle().clone());
    find.set_shared(shared.clone());

    let mut app = App {
        shared: shared.clone(),
        rt: rt.handle().clone(),
        mgr: GlobalHotKeyManager::new().expect("hotkeys"),
        hk: HashMap::new(),
        keys: HashMap::new(),
        web: WebContext::new(Some(
            std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
                .join("orbit-rs")
                .join("webview"),
        )),
        ring: None,
        card: None,
        settings: None,
        flash: None,
        flash_hide: None,
        manual: None,
        manual_tx: None,
        bound: HashMap::new(),
        chat: None,
        speech: Default::default(),
        voice: Default::default(),
        agent: Default::default(),
        upd: Default::default(),
        tray_menu: tray_menu.clone(),
        tray_update: update_item,
        region: None,
        screen_tool: false,
        capturing: false,
        tutorial: None,
        tutorial_keys: vec![],
        after_tour: false,
        shortcut_error: false,
        tray,
        find,
        find_win: None,
        find_voice_pending: false,
        find_leaving: false,
        bars: Vec::new(),
        bar_cfg,
        bar_on,
        bar_slots,
        bar_next_id: 0,
        bar_nav: false,
        bar_nav_id: 0,
        bar_always,
        bar_fluid,
        bar_hover_open,
        bar_fold,
        sys,
        tray_bar: bar_item,
        tray_bar_safe: bar_safe_item,
        tray_tutorial: tutorial_item,
        tray_translate: translate_item,
        tray_stop: stop_item,
        tray_chat: chat_item,
        tray_find: find_item,
        theme: wry::Theme::Auto,
        ui_lang,
        tray_settings: settings_item,
        tray_quit: quit,
        rs: RingState::default(),
        cs: CardState::default(),
        esc: vec![],
        esc_id: None,
        ticking,
        proxy,
    };

    let cfg = shared.store.load_settings();
    // Bind each on its own so one taken shortcut does not leave the others dead.
    let mut first_error = false;
    for (role, accel, target) in [
        ("ring", &cfg.shortcut, Target::Ring),
        ("speak", &cfg.speak_shortcut, Target::Speak),
        ("translate", &cfg.translate_shortcut, Target::Translate),
    ] {
        if !app.bind_key(role, accel, target).is_empty() {
            eprintln!("Shortcut unavailable: {accel}");
            first_error = true;
        }
    }
    let _ = app.bind_key("chat", &cfg.chat_shortcut, Target::Chat);
    if app.find.enabled() {
        app.find.start();
    }
    app.rebind_find();
    let _ = app.proxy.send_event(Ev::BarApply);
    if cfg.voice_commands
        && !app
            .bind_key("voice", &cfg.voice_shortcut, Target::Voice)
            .is_empty()
    {
        eprintln!("Shortcut unavailable: {}", cfg.voice_shortcut);
        first_error = true;
    }
    if cfg.voice_commands && cfg.agent_control {
        let _ = app.bind_key("agent", &cfg.agent_shortcut, Target::Agent);
    }
    app.shortcut_error = first_error;
    let _ = app.proxy.send_event(Ev::VoiceEnable(cfg.voice_commands));
    if orbit_win::autostart::is_installed_build() {
        orbit_win::autostart::set(cfg.auto_start);
    }
    {
        // Electron told Orbit when Windows changed theme; here the two registry values are checked every couple of seconds.
        let p = app.proxy.clone();
        std::thread::spawn(move || {
            let mut last = (
                orbit_win::theme::apps_use_dark(),
                orbit_win::theme::taskbar_is_dark(),
            );
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let now = (
                    orbit_win::theme::apps_use_dark(),
                    orbit_win::theme::taskbar_is_dark(),
                );
                if now != last {
                    last = now;
                    if p.send_event(Ev::SystemTheme).is_err() {
                        break;
                    }
                }
            }
        });
    }
    updater::schedule(app.proxy.clone());
    {
        let p = app.proxy.clone();
        orbit_win::instance::serve(move || {
            let _ = p.send_event(Ev::OpenSettings); // a second launch opens Settings in the running instance
        });
    }
    let _ = app.proxy.send_event(Ev::Warm);
    let _ = app.proxy.send_event(Ev::Startup);
    std::thread::spawn({
        let s = shared.clone();
        move || loop {
            let _ = s.store.history_list(); // prunes entries older than 7 days; the app can stay open for days
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
    if std::env::args().any(|a| a == "--tutorial") {
        let _ = app.proxy.send_event(Ev::ShowTutorial);
    }
    if std::env::args().any(|a| a == "--settings") {
        let _ = app.proxy.send_event(Ev::OpenSettings);
    }
    std::thread::spawn({
        let s = shared.clone();
        move || s.capture.warm_up()
    });
    let _keep = rt;

    event_loop.run(move |event, target, flow| {
        *flow = ControlFlow::Wait;
        let ev = match event {
            Event::UserEvent(ev) => ev,
            Event::WindowEvent {
                window_id,
                event: tao::event::WindowEvent::CloseRequested,
                ..
            } => {
                if app.settings.as_ref().is_some_and(|s| s.id() == window_id) {
                    app.settings = None; // closing Settings destroys it; the app stays in the tray
                } else if app.find_win.as_ref().is_some_and(|w| w.id() == window_id) {
                    if let Some(w) = app.find_win.as_ref() {
                        w.hide();
                    }
                } else if app.chat.as_ref().is_some_and(|c| c.id() == window_id) {
                    app.cancel_dictation();
                    if let Some(c) = app.chat.as_ref() {
                        c.hide(); // closing only hides the chat, so the conversation survives until Orbit quits
                    }
                }
                return;
            }
            Event::WindowEvent {
                window_id,
                event: tao::event::WindowEvent::Focused(false),
                ..
            } => {
                if app.find_win.as_ref().is_some_and(|w| w.id() == window_id) {
                    app.find_leave();
                }
                return;
            }
            _ => return,
        };
        match ev {
            Ev::Tick => app.tick(target),
            Ev::Quit => {
                for b in app.bars.iter_mut() {
                    b.remove();
                }
                bar_sys::sync_taskbar(&app.shared.store.dir, false);
                bar_sys::sync_toasts(&app.shared.store.dir, false);
                // A clean quit is a healthy end: the start counter goes back to 0.
                let _ = std::fs::write(
                    app.shared.store.dir.join("bar-boot.json"),
                    orbit_core::bar::starts_json(0),
                );
                *flow = ControlFlow::Exit
            }
            Ev::BarApply => app.bar_apply(target),
            Ev::BarSafe => app.bar_safe(target),
            Ev::BarToggle => {
                app.bar_cfg.enabled = !app.bar_cfg.enabled;
                app.bar_save();
                app.bar_apply(target);
            }
            Ev::BarStep(id, step) => {
                use orbit_core::bar::Step;
                if step == Step::Close && app.bar_nav_id == id {
                    app.bar_nav_stop();
                }
                if let Some(b) = app.bar_mut(id) {
                    match step {
                        Step::Ring => b.ring(),
                        Step::CancelRing => b.cancel_ring(),
                        Step::Open => b.open(),
                        Step::Close => b.close(),
                        Step::None => {}
                    }
                }
            }
            Ev::BarFluid(id, step) => {
                use orbit_core::island::FluidStep;
                if step == FluidStep::Close && app.bar_nav_id == id {
                    app.bar_nav_stop();
                }
                if let Some(b) = app.bar_mut(id) {
                    match step {
                        FluidStep::Peek(on) => b.peek(on),
                        FluidStep::Open => b.open(),
                        FluidStep::Close => b.close(),
                        FluidStep::None => {}
                    }
                }
            }
            Ev::BarDrop(id, ev) => app.bar_drop(target, id, ev),
            Ev::WinTap => app.win_tap(),
            Ev::BarOsd(level, muted) => {
                for b in app.bars.iter_mut() {
                    b.osd();
                    b.emit("bar-osd", &json!({"level": level, "muted": muted}));
                }
            }
            Ev::BarStats(cpu, ram, full) => {
                let busy = full.is_some();
                app.bar_keys(busy);
                // Explorer shows its taskbar again now and then (a restart, some shortcuts): hide it again while the bar replaces it.
                if app.bar_cfg.enabled
                    && app.bar_cfg.hide_taskbar
                    && !busy
                    && orbit_win::sysbar::taskbar_visible()
                {
                    orbit_win::sysbar::set_taskbar_shown(false);
                }
                if app.bar_cfg.enabled {
                    // Screens added, removed, moved, resized or rescaled, or the pointer on another screen: the bars follow.
                    app.bar_sync();
                    for b in app.bars.iter_mut() {
                        b.expire_morph();
                        b.set_suppressed(full == Some(b.rect()));
                        b.emit("bar-stats", &json!({"cpu": cpu, "ram": ram}));
                    }
                }
            }
            Ev::Loaded(Win::Bar(id)) => {
                if let Some(b) = app.bar_mut(id) {
                    b.on_loaded();
                }
                app.sys.resend();
            }
            Ev::BarSys(v) => {
                // The page's last beat of a launch: the release, or the failure it reads for a moment.
                let hold = match v["launch"].as_str() {
                    Some("failed") => Some(3200),
                    Some(_) => Some(700),
                    None => None,
                };
                for b in app.bars.iter_mut() {
                    if let Some(ms) = hold {
                        b.app_launched(ms);
                    }
                    b.emit("bar-sys", &v);
                }
            }
            Ev::Ipc(Win::Bar(id), body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    app.bar_ipc(id, &v);
                }
            }
            Ev::OpenSettings => app.open_settings(target),
            Ev::ToggleChat => app.toggle_chat(target),
            // First launch: the tour opens immediately; the privacy notice follows it (its dialog would sit under the overlay).
            Ev::Startup => {
                if app.shared.store.marker_seen("tutorial-done") {
                    app.run_after_tour();
                } else {
                    app.start_tutorial(target, true);
                }
            }
            Ev::ShowTutorial => app.start_tutorial(target, false),
            Ev::FirstRunDone => {
                if app.shortcut_error {
                    app.shortcut_error = false;
                    app.open_settings(target); // let the user pick another shortcut
                }
            }
            Ev::Loaded(Win::Tutorial) => {
                if let Some(t) = app.tutorial.as_mut() {
                    t.on_loaded();
                }
            }
            Ev::Ipc(Win::Tutorial, body) => {
                if serde_json::from_str::<Value>(&body).is_ok_and(|v| v["ch"] == "tutorial-done") {
                    app.close_tutorial();
                }
            }
            Ev::Chat(ch, payload) => {
                if let Some(c) = app.chat.as_mut() {
                    c.emit(ch, &payload);
                }
            }
            Ev::Loaded(Win::Chat) => {
                if let Some(c) = app.chat.as_mut() {
                    c.on_loaded();
                }
            }
            Ev::Ipc(Win::Chat, body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    app.chat_ipc(target, &v);
                }
            }
            Ev::Warm => app.warm_up(target),
            Ev::RefreshUi => app.refresh_ui(target),
            Ev::AskText(tx) => app.ask_text(target, tx),
            Ev::SpeakKey(t) => app.speak_key(target, t),
            Ev::StopSpeaking => app.stop_speaking(),
            Ev::SpeakText(text, translate) => {
                if translate {
                    app.speak_translated(target, text);
                } else {
                    let cfg = app.shared.store.load_settings();
                    app.speak(target, &text, &cfg.voice, cfg.rate, false);
                }
            }
            Ev::SpeakAnswer(text) => {
                let cfg = app.shared.store.load_settings();
                app.speak(target, &text, &cfg.voice, cfg.rate, true);
            }
            Ev::SpeakTest(voice, rate) => {
                if app.is_speaking() {
                    app.stop_speaking();
                } else {
                    app.speak(
                        target,
                        "This is how Orbit will read your text aloud.",
                        &voice,
                        rate,
                        false,
                    );
                }
            }
            Ev::CaptureDone => app.capturing = false,
            Ev::Speech(job, ch, payload) => app.speech_message(job, ch, payload),
            Ev::SpeechText(job, r) => app.speech_text_ready(job, r),
            Ev::Transcript(id, r) => app.transcript_done(target, id, r),
            Ev::VoiceEnable(on) => app.set_voice_enabled(target, on),
            Ev::PressVoice(_) => {}
            Ev::ScreenTool(id, cap) => app.start_screen_tool(id, cap),
            Ev::ScreensGrabbed(id, cap, shots) => app.screens_grabbed(target, id, cap, shots),
            Ev::ScreenToolDone => app.screen_tool = false,
            Ev::AgentRender(v) => app.agent_render(target, v),
            Ev::AgentAsk(v, tx) => app.agent_ask(target, v, tx),
            Ev::AgentResolve => app.agent_resolve(false),
            Ev::AgentEnded(msg, ok) => app.agent_ended(target, msg, ok),
            Ev::FlashPointer => app.flash_pointer(target),
            Ev::SystemTheme => {
                // Windows switched between light and dark: "System" follows it, and the tray glyph follows the taskbar.
                let cfg = app.shared.store.load_settings();
                app.apply_theme(&cfg);
                let _ = app.tray.set_icon(Some(tray_icon()));
            }
            Ev::FindStatus => app.find_status_push(),
            Ev::FindResults(v) => {
                if app.find_voice_pending && v["ok"] == true {
                    app.find_voice_pending = false;
                    let n = v["hits"].as_array().map(|h| h.len()).unwrap_or(0);
                    let say = match n {
                        0 => "I found nothing.".to_string(),
                        1 => "I found one file.".to_string(),
                        n => format!("I found {n} files."),
                    };
                    let cfg = app.shared.store.load_settings();
                    app.speak(target, &say, &cfg.voice, cfg.rate, false);
                }
                if let Some(w) = app.find_win.as_mut() {
                    w.emit("find-results", &v);
                }
            }
            Ev::FindResolve(id, v) => {
                if let Some(w) = app.find_win.as_ref() {
                    w.resolve(id, &v);
                }
            }
            Ev::FindHide => {
                if std::mem::take(&mut app.find_leaving) {
                    if let Some(w) = app.find_win.as_ref() {
                        w.hide();
                    }
                }
            }
            Ev::ToggleFind => app.toggle_find(target),
            Ev::Loaded(Win::Find) => {
                if let Some(w) = app.find_win.as_mut() {
                    w.on_loaded();
                }
            }
            Ev::Ipc(Win::Find, body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    app.find_ipc(&v);
                }
            }
            Ev::UpdateCheck(r) => app.update_check(r),
            Ev::UpdateResult(r, res) => app.update_result(target, r, res),
            Ev::UpdateDownloaded(r) => app.update_downloaded(r),
            Ev::UpdateOpen => app.update_open(),
            Ev::ApplyUpdate => app.apply_update(),
            Ev::Loaded(Win::Agent) => app.agent_chip_loaded(),
            Ev::Ipc(Win::Agent, _) => {}
            Ev::ShowRingWithText(t) => {
                app.close_popup();
                app.ring_show(target, Some(t));
            }
            Ev::Loaded(Win::Speech) => {
                if let Some(c) = app.speech.win.as_mut() {
                    c.on_loaded();
                }
            }
            Ev::Loaded(Win::Recorder) => {
                if let Some(r) = app.voice.rec.as_mut() {
                    r.on_loaded();
                }
            }
            Ev::Loaded(Win::Region(i)) => app.region_loaded(i),
            Ev::Ipc(Win::Speech, body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    app.speech_ipc(&v);
                }
            }
            Ev::Ipc(Win::Recorder, body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    app.recorder_ipc(target, &v);
                }
            }
            Ev::Ipc(Win::Region(i), body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    app.region_ipc(i, &v);
                }
            }
            Ev::Loaded(Win::Flash) => {
                if let Some(f) = app.flash.as_mut() {
                    f.on_loaded();
                }
            }
            Ev::Loaded(Win::Manual) => {
                if let Some(w) = app.manual.as_mut() {
                    w.on_loaded();
                }
            }
            Ev::Ipc(Win::Flash, _) => {}
            Ev::Ipc(Win::Manual, body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    match v["ch"].as_str() {
                        Some("manual-submit") => {
                            app.settle_manual(v["a"][0].as_str().unwrap_or("").to_string())
                        }
                        Some("manual-cancel") => app.settle_manual(String::new()),
                        _ => {}
                    }
                }
            }
            Ev::Resolve(id, v) => app.settings_resolve(Some(id), v),
            Ev::Hotkey(id) => match app.hk.get(&id).copied() {
                Some(Target::Ring) => app.toggle_ring(target),
                Some(Target::Chat) => app.toggle_chat(target),
                Some(Target::Find) => app.toggle_find(target),
                Some(Target::AgentEnter) => app.agent_resolve(true),
                Some(Target::Speak) => app.speak_key(target, false),
                Some(Target::Translate) => app.speak_key(target, true),
                Some(Target::Voice) => {
                    let accel = app
                        .bound
                        .get("voice")
                        .map(|(a, _)| a.clone())
                        .unwrap_or_default();
                    app.press_voice(target, &accel, false);
                }
                Some(Target::Agent) => {
                    let accel = app
                        .bound
                        .get("agent")
                        .map(|(a, _)| a.clone())
                        .unwrap_or_default();
                    app.press_voice(target, &accel, true);
                }
                Some(Target::TutorialNext) => {
                    if let Some(t) = app.tutorial.as_mut() {
                        t.emit("tutorial-next", &Value::Null);
                    }
                }
                Some(Target::Nav(n)) => app.nav(n),
                Some(Target::Popup(k)) => app.popup_key(k),
                Some(Target::Esc) => app.on_escape(),
                Some(Target::BarKey) => app.bar_nav_toggle(),
                Some(Target::BarNav(k)) => app.bar_nav_key(k),
                None => {}
            },
            Ev::Loaded(Win::Settings) => {}
            Ev::Ipc(Win::Settings, body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    app.settings_ipc(&v);
                }
            }
            Ev::Loaded(Win::Ring) => {
                if let Some(r) = app.ring.as_mut() {
                    r.on_loaded();
                }
            }
            Ev::Loaded(Win::Card) => {
                if let Some(c) = app.card.as_mut() {
                    c.on_loaded();
                }
            }
            Ev::Ipc(Win::Card, body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    app.card_ipc(&v);
                }
            }
            Ev::Ipc(Win::Ring, _) => {} // the ring takes no input and has no channels
            Ev::Captured(id, text) => app.on_captured(id, text),
            Ev::ShowPopup(p, cancel) => app.show_popup(target, p, cancel),
            Ev::Partial(t) => {
                if app.cs.kind == "loading" {
                    if let Some(c) = app.card.as_mut() {
                        c.emit("popup-partial", &Value::String(t));
                    }
                }
            }
            Ev::ClosePopup => app.close_popup(),
        }
    });
}
