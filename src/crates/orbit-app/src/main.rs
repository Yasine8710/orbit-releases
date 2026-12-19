//! Orbit (Rust): tray app, ring menu, result card. Phase 1 core flow.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod agent_run;
mod chat_win;
mod keymap;
mod overlay;
mod pipeline;
mod platform;
mod screen_tool;
mod settings_ipc;
mod settings_win;
mod speech;
mod store;
#[cfg(target_os = "linux")]
mod tts;
mod updater;
mod voice;

use global_hotkey::hotkey::HotKey;
#[cfg(windows)]
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use orbit_core::actions::{ring_actions, Action, TOOLS};
use orbit_core::kind::{badge_action, classify_selection, order_action_ids};
use orbit_core::layout::{
    menu_size, place_arc, place_dock, BADGE_H, BADGE_OFFSET, BADGE_W, LIST_OFFSET, RING,
};
use orbit_core::place::{place_popup, Pt, Rect};
use orbit_core::settings::{
    MenuStyle, MouseTrigger, PopupTextAlign, PopupTextDir, Settings, MAX_POPUP_FONT_SIZE,
    MIN_POPUP_FONT_SIZE,
};
#[cfg(target_os = "linux")]
use orbit_linux as sys;
use orbit_providers::CancellationToken;
#[cfg(windows)]
use orbit_win as sys;
use overlay::{Overlay, Win};
use pipeline::{Popup, Shared};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sys::{
    capture::{Capture, SelectionProbe},
    clipboard, keys, screen, wheel,
};
use tao::event::Event;
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopWindowTarget};
use tokio::sync::watch;
use wry::WebContext;

pub enum Ev {
    Tick,
    Wheel(i32),
    RingClick,
    DismissRing,
    DismissBadge,
    QuickOpen(i32, i32),
    HoldRelease,
    SelectionCandidate(i32, i32, bool),
    ShowBadge(u64, i32, i32, Option<String>),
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
    /// Linux system voices: a script for a page, answering its speechSynthesis call.
    #[cfg(target_os = "linux")]
    Tts(Win, String),
    CaptureDone,
    Transcript(u64, Result<String, orbit_providers::ProviderError>),
    VoiceEnable(bool),
    PressVoice(bool),
    ScreenTool(String, screen_tool::Cap),
    ScreensGrabbed(String, screen_tool::Cap, Vec<sys::shots::Shot>),
    ScreenToolDone,
    AgentRender(Value),
    AgentAsk(Value, tokio::sync::oneshot::Sender<bool>),
    AgentResolve,
    AgentEnded(String, bool),
    /// Test builds only: a typed task, as if it had been spoken with the computer-control shortcut.
    #[cfg(debug_assertions)]
    AgentTask(String),
    FlashPointer,
    SystemTheme,
    UpdateCheck(Option<u64>),
    UpdateResult(Option<u64>, Result<Option<orbit_core::update::Release>, ()>),
    UpdateDownloaded(Result<std::path::PathBuf, String>),
    UpdateOpen,
    ApplyUpdate,
    ShowRingWithText(String),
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
    Send,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Ring,
    Chat,
    TutorialNext,
    AgentEnter,
    Speak,
    Translate,
    Voice,
    Agent,
    Nav(Nav),
    Popup(PopupKey),
    Esc,
}

impl Target {
    /// Bound for as long as Orbit runs, heard in every app; the others only while Orbit shows something.
    #[cfg(target_os = "linux")]
    fn global(self) -> bool {
        matches!(
            self,
            Target::Ring
                | Target::Chat
                | Target::Speak
                | Target::Translate
                | Target::Voice
                | Target::Agent
        )
    }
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

enum RingSource {
    Capture,
    PreCaptured(String),
    ScreenText(String),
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
    wheel: orbit_core::wheel::WheelSteps,
    /// Arc and Dock: the pointer inside the window (DIP) and whether the Arc opens downward.
    origin: (f64, f64),
    down: bool,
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
    rt: tokio::runtime::Handle,
    #[cfg(windows)]
    mgr: GlobalHotKeyManager,
    hk: HashMap<u32, Target>,
    keys: HashMap<u32, HotKey>,
    web: WebContext,
    ring: Option<Overlay>,
    card: Option<Overlay>,
    badge: Option<Overlay>,
    badge_text: Option<String>,
    badge_hide_at: Option<Instant>,
    badge_hovered: bool,
    badge_gen: u64,
    /// The action id the badge's label half runs, picked from the selection kind when it appeared.
    badge_pick: String,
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

/// Linux (#119): a default shortcut the desktop already uses (Ubuntu opens a terminal with Ctrl+Alt+T) moves to its
/// fallback, saved so Settings shows the key that works. A key the user chose stays, and Settings opens to say it is
/// taken, as on Windows, where nothing changes.
fn take_fallback(app: &mut App, role: &'static str, target: Target) -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let Some(fallback) = orbit_core::settings::fallback_shortcut(role) else {
        return false;
    };
    let (mut cfg, d) = (app.shared.store.load_settings(), Settings::default());
    let (field, default) = match role {
        "speak" => (&mut cfg.speak_shortcut, d.speak_shortcut),
        "translate" => (&mut cfg.translate_shortcut, d.translate_shortcut),
        "voice" => (&mut cfg.voice_shortcut, d.voice_shortcut),
        "agent" => (&mut cfg.agent_shortcut, d.agent_shortcut),
        "chat" => (&mut cfg.chat_shortcut, d.chat_shortcut),
        _ => return false,
    };
    if *field != default {
        return false;
    }
    *field = fallback.into();
    let Ok(cfg) = orbit_core::settings::validate_settings(&serde_json::to_value(&cfg).unwrap())
    else {
        return false; // the fallback clashes with a key the user chose
    };
    if !app.bind_key(role, fallback, target).is_empty() {
        return false;
    }
    let _ = app.shared.store.save_settings(&cfg);
    println!("shortcut {role} moved to its fallback (default taken by the desktop)");
    true
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi.max(lo))
}

impl App {
    // ---- hotkeys -------------------------------------------------------------------------------

    fn reg(&mut self, accel: &str, target: Target) -> Option<u32> {
        let hot = keymap::parse(accel)?;
        #[cfg(windows)]
        self.mgr.register(hot).ok()?;
        #[cfg(target_os = "linux")]
        {
            let (mods, keysym) = keymap::x11(&hot)?;
            sys::hotkeys::register(hot.id(), mods, keysym, target.global()).ok()?;
        }
        self.keys.insert(hot.id(), hot);
        self.hk.insert(hot.id(), target);
        Some(hot.id())
    }

    fn unregister(&mut self, id: u32) {
        if let Some(h) = self.keys.remove(&id) {
            #[cfg(windows)]
            let _ = self.mgr.unregister(h);
            #[cfg(target_os = "linux")]
            sys::hotkeys::unregister(h.id(), self.hk.get(&id).is_some_and(|t| t.global()));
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
            || self.badge.as_ref().is_some_and(|b| b.visible)
            || self.card.as_ref().is_some_and(|c| c.visible);
        self.ticking.store(on, Ordering::SeqCst);
    }

    fn sync_mouse_hook(&self, cfg: &Settings) {
        let mode = match cfg.mouse_trigger {
            MouseTrigger::Off => wheel::TriggerMode::Off,
            MouseTrigger::AltRight => wheel::TriggerMode::AltRight,
            MouseTrigger::CtrlRight => wheel::TriggerMode::CtrlRight,
            MouseTrigger::Middle => wheel::TriggerMode::Middle,
            MouseTrigger::RightHold => wheel::TriggerMode::RightHold,
        };
        let proxy = self.proxy.clone();
        wheel::configure(cfg.selection_button, mode, cfg.hold_ms.into(), move |e| {
            let _ = proxy.send_event(match e {
                wheel::MouseEv::Wheel(d) => Ev::Wheel(d),
                wheel::MouseEv::Click => Ev::RingClick,
                wheel::MouseEv::Dismiss => Ev::DismissRing,
                wheel::MouseEv::DismissBadge => Ev::DismissBadge,
                wheel::MouseEv::QuickOpen(x, y) => Ev::QuickOpen(x, y),
                wheel::MouseEv::HoldRelease => Ev::HoldRelease,
                wheel::MouseEv::SelectionCandidate(x, y, text_cur) => {
                    Ev::SelectionCandidate(x, y, text_cur)
                }
            });
        });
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
            self.badge_hide();
            self.ring_show(target, RingSource::Capture);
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
        self.rt.spawn(speech::warm_voice(shared.clone()));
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

    /// Opens the menu with an explicit text source (pre-captured, screen OCR, or captured on open).
    fn ring_show(&mut self, target: &EventLoopWindowTarget<Ev>, source: RingSource) {
        let cfg = self.shared.store.load_settings();
        let mut items = ring_actions(&cfg.custom_actions, &cfg.builtin_overrides);
        let (from_screen, known_text) = match source {
            RingSource::Capture => (false, None),
            RingSource::PreCaptured(t) => (false, Some(t)),
            RingSource::ScreenText(t) => (true, Some(t)),
        };
        if !from_screen {
            items.extend(TOOLS.iter().map(|(id, label)| Action {
                id: (*id).into(),
                label: (*label).into(),
                icon: None,
            }));
        } else if let Some(t) = &known_text {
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
        let bounds = self.ring_place();
        self.ring_send(true);
        if let Some(r) = self.ring.as_mut() {
            r.show();
        }
        self.bind_nav_keys();
        self.rs.wheel = Default::default();
        sys::wheel::set_ring_active(true, bounds);
        self.claim_escape(EscOwner::Menu);
        self.rs.hide_at = Some(Instant::now() + AUTO_HIDE);
        let (tx, rx) = watch::channel(None);
        self.rs.cap = Some(rx);
        if let Some(t) = known_text {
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
            let html = match style {
                MenuStyle::List => include_str!("../../../ui/radial-menu/list.html"),
                MenuStyle::Arc => include_str!("../../../ui/radial-menu/arc.html"),
                MenuStyle::Dock => include_str!("../../../ui/radial-menu/dock.html"),
                MenuStyle::Ring => include_str!("../../../ui/radial-menu/menu.html"),
            };
            let r = Overlay::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                Win::Ring,
                html,
                (w, h),
            );
            // Linux keeps the keyboard-and-wheel ring: clicks go to the app underneath, as before.
            #[cfg(target_os = "linux")]
            r.click_through();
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
            .map(|a| json!({"id": a.id, "label": a.label, "icon": a.icon}))
            .collect();
        let payload = json!({"actions": actions, "index": self.rs.index, "reveal": reveal,
            "origin": [self.rs.origin.0, self.rs.origin.1], "down": self.rs.down});
        if let Some(r) = self.ring.as_mut() {
            r.emit("menu-state", &payload);
        }
    }

    fn ring_hide(&mut self) {
        self.rs.open_id += 1; // a capture still in flight must not reorder a closed ring
        self.rs.hide_at = None;
        self.unbind_nav_keys();
        sys::wheel::set_ring_active(false, None);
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

    fn ring_place(&mut self) -> Option<sys::wheel::RectI> {
        let style = self.rs.style?;
        let (cx, cy) = screen::cursor();
        let m = screen::monitor_at(cx, cy);
        let s = m.scale;
        let (w, h) = menu_size(style, self.rs.items.len());
        let (pw, ph) = (w * s, h * s);
        let area = Rect {
            x: m.work.x,
            y: m.work.y,
            width: m.work.w,
            height: m.work.h,
        };
        let (x, y) = match style {
            MenuStyle::List => {
                let p = place_popup(Pt { x: cx, y: cy }, area, pw, ph, 0.0, LIST_OFFSET * s);
                (p.x, p.y)
            }
            MenuStyle::Arc | MenuStyle::Dock => {
                let p = if style == MenuStyle::Arc {
                    place_arc(cx, cy, area, s)
                } else {
                    place_dock(cx, cy, area, s, self.rs.items.len())
                };
                self.rs.origin = p.origin;
                self.rs.down = p.down;
                (p.x, p.y)
            }
            MenuStyle::Ring => (
                (clamp(cx - RING * s / 2.0, m.work.x, m.work.x + m.work.w - pw)).round(),
                (clamp(cy - RING * s / 2.0, m.work.y, m.work.y + m.work.h - ph)).round(),
            ),
        };
        let (bx, by, bw, bh) = (x as i32, y as i32, pw.round() as u32, ph.round() as u32);
        if let Some(r) = self.ring.as_ref() {
            r.set_bounds(bx, by, bw, bh);
        }
        Some(sys::wheel::RectI {
            x: bx,
            y: by,
            w: bw as i32,
            h: bh as i32,
        })
    }

    fn ring_ipc(&mut self, v: &Value) {
        if !self.ring_open() {
            return;
        }
        let ch = v["ch"].as_str().unwrap_or("");
        let idx = v["a"][0].as_u64().map(|n| n as usize);
        match ch {
            "ring-hover" => {
                if let Some(i) = idx.filter(|&i| i < self.rs.items.len()) {
                    sys::wheel::disarm_click();
                    self.rs.touched = true;
                    self.rs.index = i;
                    self.rs.hide_at = Some(Instant::now() + AUTO_HIDE);
                }
            }
            "ring-pick" => {
                if let Some(i) = idx.filter(|&i| i < self.rs.items.len()) {
                    sys::wheel::disarm_click();
                    self.rs.touched = true;
                    self.pick(i);
                }
            }
            "ring-dismiss" => self.ring_hide(),
            _ => {}
        }
    }

    // ---- floating selection badge --------------------------------------------------------------

    fn ensure_badge(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if self.badge.is_none() {
            let html = include_str!("../../../ui/selection-badge/badge.html");
            self.badge = Some(Overlay::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                Win::Badge,
                html,
                (BADGE_W, BADGE_H),
            ));
            // Made after warm-up, so it takes Orbit's Theme setting itself (Light on a dark Windows, for example).
            if let Some(b) = self.badge.as_ref() {
                platform::set_view_theme(&b.view, &b.window, self.theme);
            }
        }
    }

    fn badge_hide(&mut self) {
        self.badge_hide_at = None;
        self.badge_hovered = false;
        self.badge_text = None;
        wheel::set_badge_rect(None);
        if let Some(b) = self.badge.as_mut() {
            b.hide();
        }
        self.update_ticking();
    }

    fn badge_blocked(&self, cfg: &Settings) -> bool {
        if !cfg.selection_button || self.ring_open() || self.manual.is_some() {
            return true;
        }
        if self.screen_tool || self.capturing || self.region.is_some() {
            return true;
        }
        if self.voice_busy() || self.agent_busy() || keys::foreground_is_self() {
            return true;
        }
        if self.card.as_ref().is_some_and(|c| c.visible) {
            return true;
        }
        self.tutorial.as_ref().is_some_and(|t| t.visible)
    }

    fn on_selection_candidate(&mut self, x: i32, y: i32, is_text_cursor: bool) {
        let cfg = self.shared.store.load_settings();
        if self.badge_blocked(&cfg) {
            return;
        }
        self.badge_gen = self.badge_gen.wrapping_add(1);
        let gen = self.badge_gen;
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            // Let the source app finish committing the drag/double-click selection to UIA.
            std::thread::sleep(Duration::from_millis(90));
            match shared.capture.probe_selection_at(x, y) {
                SelectionProbe::Password => {}
                SelectionProbe::Text(text) => {
                    shared.send(Ev::ShowBadge(gen, x, y, Some(text)));
                }
                // On an I-beam cursor (e.g. browsers/PDFs that hide UIA selections), show the badge without touching
                // the clipboard; a key copy runs only if the user explicitly clicks the badge.
                SelectionProbe::Empty if is_text_cursor => {
                    shared.send(Ev::ShowBadge(gen, x, y, None));
                }
                SelectionProbe::Empty => {}
            }
        });
    }

    fn show_badge(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        gen: u64,
        x: i32,
        y: i32,
        text: Option<String>,
    ) {
        if gen != self.badge_gen {
            return;
        }
        let cfg = self.shared.store.load_settings();
        if self.badge_blocked(&cfg) {
            return;
        }
        self.ensure_badge(target);
        let m = screen::monitor_at(x as f64, y as f64);
        let s = m.scale;
        let (pw, ph) = (BADGE_W * s, BADGE_H * s);
        let area = Rect {
            x: m.work.x,
            y: m.work.y,
            width: m.work.w,
            height: m.work.h,
        };
        let p = place_popup(
            Pt {
                x: x as f64,
                y: y as f64,
            },
            area,
            pw,
            ph,
            0.0,
            BADGE_OFFSET * s,
        );
        let (bx, by, bw, bh) = (
            p.x.round() as i32,
            p.y.round() as i32,
            pw.round() as u32,
            ph.round() as u32,
        );
        // Word: Translate, sentence: Explain, paragraph: Summarize. Falls back to the first visible action if that one
        // is hidden. Only the kind is derived; the text is never logged.
        let actions = ring_actions(&cfg.custom_actions, &cfg.builtin_overrides);
        let want = badge_action(classify_selection(text.as_deref()));
        let pick = actions.iter().find(|a| a.id == want).or(actions.first());
        let label = pick.map_or("Translate".to_string(), |a| a.label.clone());
        self.badge_pick = pick.map_or("translate".to_string(), |a| a.id.clone());
        self.badge_text = text;
        self.badge_hovered = false;
        self.badge_hide_at = Some(Instant::now() + Duration::from_secs(4));
        if let Some(b) = self.badge.as_mut() {
            b.set_bounds(bx, by, bw, bh);
            b.emit("badge-show", &json!({ "label": label }));
            b.show();
        }
        wheel::set_badge_rect(Some(wheel::RectI {
            x: bx,
            y: by,
            w: bw as i32,
            h: bh as i32,
        }));
        self.update_ticking();
    }

    fn badge_ipc(&mut self, target: &EventLoopWindowTarget<Ev>, v: &Value) {
        match v["ch"].as_str().unwrap_or("") {
            "badge-open" => {
                let text = self.badge_text.take();
                self.badge_hide();
                self.stop_speaking();
                let source = match text {
                    Some(t) if !t.trim().is_empty() => RingSource::PreCaptured(t),
                    _ => RingSource::Capture,
                };
                self.ring_show(target, source);
                self.flash(target);
            }
            "badge-run" => {
                let text = self.badge_text.take().filter(|t| !t.trim().is_empty());
                self.badge_hide();
                self.stop_speaking();
                let rx = match text {
                    Some(t) => {
                        let (_tx, rx) = watch::channel(Some(t));
                        rx
                    }
                    None => {
                        let (tx, rx) = watch::channel(None);
                        let shared = self.shared.clone();
                        std::thread::spawn(move || {
                            let captured = shared.capture.capture_selection();
                            let _ = tx.send(Some(captured));
                        });
                        rx
                    }
                };
                let shared = self.shared.clone();
                self.rt.spawn(pipeline::run_pick(
                    shared,
                    self.badge_pick.clone(),
                    Some(rx),
                    false,
                ));
            }
            "badge-hover" => {
                let inside = v["a"][0].as_bool().unwrap_or(false);
                self.badge_hovered = inside;
                if !inside && self.badge.as_ref().is_some_and(|b| b.visible) {
                    self.badge_hide_at = Some(Instant::now() + Duration::from_millis(2500));
                }
            }
            _ => {}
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

    /// Wheel up moves back, wheel down moves on, one action per notch.
    /// After a wheel step, clicking anywhere runs the highlighted action until the pointer moves onto another action.
    fn wheel(&mut self, delta: i32) {
        if !self.ring_open() {
            return;
        }
        let steps = self.rs.wheel.add(delta);
        let nav = if steps > 0 { Nav::Up } else { Nav::Down };
        for _ in 0..steps.unsigned_abs() {
            self.nav(nav);
        }
        if steps != 0 {
            sys::wheel::arm_click();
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
        let seconds = if kind == "loading" || kind == "confirm" {
            0
        } else {
            cfg.popup_auto_close_seconds as u32
        };
        self.cs.close_seconds = seconds;
        let mut payload = popup.json();
        payload["autoCloseSeconds"] = json!(seconds);
        payload["fixedHeight"] = json!(FIXED_H - 2.0 * M);
        payload["fontSize"] = json!(cfg.popup_font_size);
        payload["textAlign"] = json!(cfg.popup_text_align);
        payload["textDir"] = json!(cfg.popup_text_dir);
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
            kind == "confirm",
        );
        self.update_ticking();
    }

    // Modifier-based global keys, bound only while the card is visible. Plain Enter/Esc would be swallowed in whatever app the user is typing in,
    // so plain Enter is bound only while the send ask waits: the card never takes focus, and Enter is the key people press to answer it.
    fn bind_popup_keys(&mut self, copy: bool, settings: bool, replace: bool, send: bool) {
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
        if send {
            want.push(("Enter", PopupKey::Send));
        }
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
            PopupKey::Send => self.shared.answer_destination(true),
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
        self.shared.answer_destination(false); // closing the asking card is a No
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

    fn apply_popup_style(&mut self, a: &Value) {
        let Some(obj) = a.as_object() else {
            return;
        };
        let mut cfg = self.shared.store.load_settings();
        if let Some(sz) = obj.get("fontSize").and_then(Value::as_u64) {
            cfg.popup_font_size = (sz as u8).clamp(MIN_POPUP_FONT_SIZE, MAX_POPUP_FONT_SIZE);
        }
        if let Some(align) = obj
            .get("textAlign")
            .and_then(|v| serde_json::from_value::<PopupTextAlign>(v.clone()).ok())
        {
            cfg.popup_text_align = align;
        }
        if let Some(dir) = obj
            .get("textDir")
            .and_then(|v| serde_json::from_value::<PopupTextDir>(v.clone()).ok())
        {
            cfg.popup_text_dir = dir;
        }
        self.cs.pinned = true;
        if self.cs.following {
            self.cs.anchor = screen::cursor();
            self.cs.following = false;
        }
        let _ = self.shared.store.save_settings(&cfg);
    }

    fn apply_popup_size(&mut self, a: &Value) {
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

    fn apply_popup_hover(&mut self, a: &Value) {
        match a.as_bool() {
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
            "popup-hover" => self.apply_popup_hover(a),
            "popup-cancel" => {
                if self.cs.kind == "confirm" {
                    self.close_popup();
                } else if let Some(c) = &self.cs.cancel {
                    c.cancel();
                }
            }
            "popup-send" => self.shared.answer_destination(true),
            "popup-expand" => {
                if let Some(open) = a.as_bool() {
                    self.cs.expanded = open; // the page re-measures right after and sends popup-size
                }
            }
            "popup-style" => self.apply_popup_style(a),
            "popup-settings" => {
                self.close_popup();
                let _ = self.proxy.send_event(Ev::OpenSettings);
            }
            // The page measures its own content so short states do not leave a void above the buttons.
            "popup-size" => self.apply_popup_size(a),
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
        let s = s * screen::text_scale(); // the page's CSS pixels grow with Windows text size
        let (w, h) = (area.w / s, area.h / s); // CSS px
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
            .unwrap_or_else(|| {
                let bar = screen::monitor_at(area.x, area.y).work.y - area.y;
                if bar > 0.0 {
                    (w - 100.0, bar / s / 2.0) // a panel at the top (GNOME): the tray is in its right corner
                } else {
                    (w - 60.0, h - 24.0)
                }
            });
        let html = include_str!("../../../ui/tutorial/tutorial.html");
        let mut t = Overlay::new(
            target,
            self.proxy.clone(),
            &mut self.web,
            Win::Tutorial,
            html,
            (w, h),
        );
        t.cover(area.x as i32, area.y as i32, area.w as u32, area.h as u32);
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
                sys::dialog::info(&title, &message, &detail);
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
            let dark = self.dark(&cfg).unwrap_or_else(sys::theme::apps_use_dark);
            self.chat = Some(chat_win::ChatWin::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                dark,
                self.ui_lang,
            ));
        }
        let Some(c) = self.chat.as_mut() else { return };
        if c.is_open() {
            c.hide();
            return;
        }
        if !c.is_visible() {
            c.place();
        }
        c.show();
        c.emit("chat-focus", &Value::Null);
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
        for o in [self.ring.as_ref(), self.card.as_ref(), self.badge.as_ref()]
            .into_iter()
            .flatten()
        {
            platform::set_view_theme(&o.view, &o.window, t);
        }
        let dark = self.dark(cfg).unwrap_or_else(sys::theme::apps_use_dark);
        if let Some(s) = self.settings.as_ref() {
            s.set_theme(t, dark);
        }
        if let Some(c) = self.chat.as_ref() {
            c.set_theme(dark);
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
        self.ring_hide();
        self.badge_hide();
        self.close_popup();
        self.rs.style = None;
        self.ring = None;
        self.card = None;
        self.badge = None;
        self.flash = None;
        if self.manual.as_ref().is_some_and(|m| !m.visible) {
            self.manual = None;
        }
        if self.tutorial.as_ref().is_some_and(|t| !t.visible) {
            self.tutorial = None;
        }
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
        let dark = self.dark(&cfg).unwrap_or_else(sys::theme::apps_use_dark);
        let s = settings_win::SettingsWin::new(
            target,
            self.proxy.clone(),
            &mut self.web,
            dark,
            self.ui_lang,
        );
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
        if self.ring_open() && self.rs.hide_at.is_some_and(|t| now >= t) {
            self.ring_hide();
        }
        if self.badge.as_ref().is_some_and(|b| b.visible)
            && !self.badge_hovered
            && self.badge_hide_at.is_some_and(|t| now >= t)
        {
            self.badge_hide();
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
        &sys::theme::user_locale(),
    )
}

fn tray_icon() -> tray_icon::Icon {
    let dark = sys::theme::taskbar_is_dark();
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

fn main() {
    // Before GTK and before any thread: Orbit's private font setup (Selawik for Segoe UI) and WebKitGTK's renderer.
    #[cfg(target_os = "linux")]
    sys::fonts::prepare();
    #[cfg(target_os = "linux")]
    sys::webkit::prepare();
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--probe") {
        return probe(args.get(2).map(String::as_str).unwrap_or("Bonjour"));
    }
    let crash_log = store::Store::new().dir.join("crash.log");
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let at = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_default();
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("");
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = std::fs::create_dir_all(crash_log.parent().unwrap_or(&crash_log));
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&crash_log)
        {
            use std::io::Write;
            let _ = f.write_all(orbit_core::crash::crash_line(secs, &at, msg).as_bytes());
        }
        default_hook(info);
    }));
    if !sys::instance::claim() {
        return; // a second launch opens Settings in the running instance once Settings exists
    }
    // The installer adds WebView2 when it is missing; a portable copy has no installer, so it says what is needed.
    #[cfg(windows)]
    if wry::webview_version().is_err() {
        if sys::dialog::ask_yes_no(
            "Orbit",
            "Orbit needs the Microsoft WebView2 runtime, which is missing on this PC.",
            "Open Microsoft's download page? Start Orbit again once it is installed.",
        ) {
            sys::shell::open_url("https://developer.microsoft.com/microsoft-edge/webview2/");
        }
        return;
    }
    #[cfg(target_os = "linux")]
    sys::wayland::prepare(); // before any other thread and before GTK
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
    #[cfg(windows)]
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state == HotKeyState::Pressed {
            let _ = p.send_event(Ev::Hotkey(e.id));
        }
    }));
    #[cfg(target_os = "linux")]
    sys::hotkeys::start(move |id| {
        let _ = p.send_event(Ev::Hotkey(id));
    });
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

    let mut app = App {
        shared: shared.clone(),
        rt: rt.handle().clone(),
        #[cfg(windows)]
        mgr: GlobalHotKeyManager::new().expect("hotkeys"),
        hk: HashMap::new(),
        keys: HashMap::new(),
        web: WebContext::new(Some(
            sys::paths::portable_data()
                .unwrap_or_else(|| sys::paths::local().join("orbit-rs"))
                .join("webview"),
        )),
        ring: None,
        card: None,
        badge: None,
        badge_text: None,
        badge_hide_at: None,
        badge_hovered: false,
        badge_gen: 0,
        badge_pick: "translate".into(),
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
        tray_tutorial: tutorial_item,
        tray_translate: translate_item,
        tray_stop: stop_item,
        tray_chat: chat_item,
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
    let mut keys = vec![
        ("ring", cfg.shortcut.clone(), Target::Ring),
        ("speak", cfg.speak_shortcut.clone(), Target::Speak),
        (
            "translate",
            cfg.translate_shortcut.clone(),
            Target::Translate,
        ),
        ("chat", cfg.chat_shortcut.clone(), Target::Chat),
    ];
    if cfg.voice_commands {
        keys.push(("voice", cfg.voice_shortcut.clone(), Target::Voice));
        if cfg.agent_control {
            keys.push(("agent", cfg.agent_shortcut.clone(), Target::Agent));
        }
    }
    let mut first_error = false;
    for (role, accel, target) in keys {
        if !app.bind_key(role, &accel, target).is_empty() && !take_fallback(&mut app, role, target)
        {
            first_error = true;
        }
    }
    app.shortcut_error = first_error;
    app.sync_mouse_hook(&cfg);
    let _ = app.proxy.send_event(Ev::VoiceEnable(cfg.voice_commands));
    if sys::autostart::is_installed_build() {
        sys::autostart::set(cfg.auto_start);
    }
    {
        // Electron told Orbit when Windows changed theme; here the two registry values are checked every couple of seconds.
        let p = app.proxy.clone();
        std::thread::spawn(move || {
            let mut last = (sys::theme::apps_use_dark(), sys::theme::taskbar_is_dark());
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let now = (sys::theme::apps_use_dark(), sys::theme::taskbar_is_dark());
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
        sys::instance::serve(move || {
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
    // Test builds only: ORBIT_AGENT_TASK runs a computer-control task a few seconds after start, so runs can be timed.
    #[cfg(debug_assertions)]
    if let Ok(task) = std::env::var("ORBIT_AGENT_TASK") {
        let proxy = app.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            let _ = proxy.send_event(Ev::AgentTask(task));
        });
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
                } else if app.chat.as_ref().is_some_and(|c| c.id() == window_id) {
                    app.cancel_dictation();
                    if let Some(c) = app.chat.as_ref() {
                        c.hide(); // closing only hides the chat, so the conversation survives until Orbit quits
                    }
                }
                return;
            }
            _ => return,
        };
        #[cfg(target_os = "linux")]
        if let Ev::Ipc(win, body) = &ev {
            if app.tts_ipc(*win, body) {
                return;
            }
        }
        match ev {
            #[cfg(target_os = "linux")]
            Ev::Tts(win, js) => app.tts_eval(win, &js),
            Ev::Tick => app.tick(target),
            Ev::Quit => {
                app.rt.block_on(orbit_providers::ollama::unload_used());
                orbit_providers::ollama::stop_started();
                sys::wheel::stop();
                *flow = ControlFlow::Exit;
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
            #[cfg(debug_assertions)]
            Ev::AgentTask(task) => app.on_voice_text(target, task, true),
            Ev::FlashPointer => app.flash_pointer(target),
            Ev::SystemTheme => {
                // Windows switched between light and dark: "System" follows it, and the tray glyph follows the taskbar.
                let cfg = app.shared.store.load_settings();
                app.apply_theme(&cfg);
                let _ = app.tray.set_icon(Some(tray_icon()));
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
                app.badge_hide();
                app.ring_show(target, RingSource::ScreenText(t));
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
            Ev::Ipc(Win::Ring, body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    app.ring_ipc(&v);
                }
            }
            Ev::Loaded(Win::Badge) => {
                if let Some(b) = app.badge.as_mut() {
                    b.on_loaded();
                }
            }
            Ev::Ipc(Win::Badge, body) => {
                if let Ok(v) = serde_json::from_str::<Value>(&body) {
                    app.badge_ipc(target, &v);
                }
            }
            Ev::Captured(id, text) => app.on_captured(id, text),
            Ev::Wheel(d) => app.wheel(d),
            Ev::RingClick => app.nav(Nav::Enter),
            Ev::DismissRing => app.ring_hide(),
            Ev::DismissBadge => app.badge_hide(),
            Ev::HoldRelease => {
                // The page knows what is under the pointer: it picks that action or closes the menu.
                if app.shared.store.load_settings().hold_release {
                    if let Some(r) = app.ring.as_mut().filter(|r| r.visible) {
                        r.emit("ring-release", &Value::Null);
                    }
                }
            }
            Ev::QuickOpen(_x, _y) => {
                keys::cancel_alt_menu();
                app.badge_hide();
                app.toggle_ring(target);
            }
            Ev::SelectionCandidate(x, y, text_cur) => app.on_selection_candidate(x, y, text_cur),
            Ev::ShowBadge(gen, x, y, text) => app.show_badge(target, gen, x, y, text),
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
