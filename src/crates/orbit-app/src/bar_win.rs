//! The Orbit Bar: a window along the top of a screen that holds the bar's page (one per screen the settings ask for, see
//! `orbit_core::screens`; every bar's page runs in the one shared WebView2 environment). The page draws everything: a compact pill at
//! rest, a waiting animation on the pill while the pointer rests on its time, then the full bar, always centred on the screen.
//!
//! The window is a plain popup made by `orbit_win::popup` (never layered, see there) and it never changes size while the bar runs.
//! What is visible and clickable is a window region that follows the state: just the compact pill at rest, the bar (and its
//! drop-down panel) while open, and the sweep between the two while the island grows or folds. Everywhere else is invisible and lets
//! clicks through to the apps. Files dropped on the pill or the bar are reported (`DropEv`) so Orbit can hand them to the chat.
//!
//! In Always mode the bar is open all the time, centred on the screen, and keeps a strip along the top free of windows (a Windows
//! AppBar), like a taskbar.
use crate::overlay::Win;
use crate::Ev;
use orbit_core::bar::{
    BarConfig, BarMode, BAR_RESERVE_H, COMPACT_H, ISLAND_MARGIN, MAX_PANEL_H, RING_MS, WINDOW_H,
};
use orbit_core::screens::Mon;
use orbit_win::popup;
use orbit_win::topbar::{self, Rect};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use wry::{
    DragDropEvent, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

const HTML: &str = include_str!("../../../ui/bar/bar.html");

/// Files dragged over the bar.
#[derive(Debug)]
pub enum DropEv {
    /// A drag with this many files entered the bar.
    Enter(usize),
    /// The files were dropped.
    Drop(Vec<PathBuf>),
    /// The drag left or was cancelled.
    Leave,
}

/// Where the page put things, in logical pixels from the screen's left edge: the open bar, the compact pill, and the part of the pill
/// that shows the time (the only part that opens the bar when the pointer rests on it). The hover thread reads it too.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Geom {
    pub open: (f64, f64),
    pub compact: (f64, f64),
    /// Height of the compact pill (taller while it shows a notice or a drop target).
    pub compact_h: f64,
    pub trigger: (f64, f64),
}

/// What the hover thread needs of one bar: written by the bar (and by Orbit for the flags), read every 30 ms.
#[derive(Debug, Default, Clone, Copy)]
pub struct Slot {
    pub id: u32,
    /// The screen the bar is on.
    pub mon: Mon,
    pub geom: Geom,
    /// Height in logical pixels of the drop-down panel under the bar (0 when closed), so the hover strip includes it.
    pub panel: f64,
    /// Keep the bar open while the keyboard drives it (the pointer being elsewhere does not close it).
    pub hold: bool,
    /// The compact pill was clicked (or the keyboard opened the bar): the hover thread opens it without the ring.
    pub click: bool,
    /// A click inside the open bar: a bar the pointer opened now folds like a clicked one.
    pub interact: bool,
}

/// Every bar's slot, one per bar window.
pub type Slots = Arc<Mutex<Vec<Slot>>>;

/// The bar's window, destroyed after the page in it (it is the last field of `BarWin`).
struct Window(isize);

impl Drop for Window {
    fn drop(&mut self) {
        popup::destroy(self.0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// Hidden: only the compact pill is visible.
    Idle,
    /// The waiting animation is running on the pill.
    Waiting,
    Open,
}

pub struct BarWin {
    id: u32,
    hwnd: isize,
    pub view: WebView,
    loaded: bool,
    pending: Vec<String>,
    suppressed: bool,
    phase: Phase,
    slots: Slots,
    geom: Geom,
    /// The island is growing or folding: everything between the compact pill and the bar stays visible until it settles.
    morphing: bool,
    /// When the grow or fold started: if the page never says it settled, the clickable area shrinks back anyway (`expire_morph`).
    morph_since: Option<Instant>,
    /// The island is showing the voice (listening, working, reading aloud): it stays visible even when the resting marker is off.
    voicing: bool,
    /// The volume the volume keys set is on the island until then.
    osd_until: Option<Instant>,
    /// An app started from this bar is shown opening on the island until then (it stays visible with the resting marker off).
    launch_until: Option<Instant>,
    /// A window is coming out of the island: while it grows, the sweep reaches down to the window's top edge.
    bridge: bool,
    /// Fluid island: the pointer touches the pill, so it is visible and clickable even when the resting marker is off.
    peeking: bool,
    /// Show the compact pill while hidden.
    hint: bool,
    /// Always mode: open all the time, centred, with the strip reserved.
    always: bool,
    docked: bool,
    /// Height in logical pixels of the drop-down panel under the bar, and where it sits across the screen (0 wide: not known).
    panel: f64,
    panel_left: f64,
    panel_w: f64,
    /// The screen the window is laid out for.
    mon: Mon,
    _win: Window,
}

impl BarWin {
    /// A bar for screen `mon`, known to the hover thread as `id`. The page is built in `ctx`, the environment every window shares.
    pub fn new(
        proxy: EventLoopProxy<Ev>,
        ctx: &mut WebContext,
        slots: Slots,
        id: u32,
        mon: Mon,
    ) -> BarWin {
        let hwnd =
            popup::create(mon.x, mon.y, 800, (WINDOW_H + MAX_PANEL_H) as i32).expect("bar window");
        let ipc = proxy.clone();
        let drops = proxy.clone();
        let view = WebViewBuilder::new_with_web_context(ctx)
            .with_additional_browser_args(crate::overlay::BROWSER_ARGS)
            .with_transparent(true)
            .with_initialization_script(crate::overlay::bridge_script())
            .with_ipc_handler(move |req| {
                let _ = ipc.send_event(Ev::Ipc(Win::Bar(id), req.into_body()));
            })
            .with_drag_drop_handler(move |e| {
                let ev = match e {
                    DragDropEvent::Enter { paths, .. } => DropEv::Enter(paths.len()),
                    DragDropEvent::Drop { paths, .. } => DropEv::Drop(paths),
                    DragDropEvent::Leave => DropEv::Leave,
                    _ => return true,
                };
                let _ = drops.send_event(Ev::BarDrop(id, ev));
                true
            })
            .with_on_page_load_handler(move |e, _| {
                if matches!(e, wry::PageLoadEvent::Finished) {
                    let _ = proxy.send_event(Ev::Loaded(Win::Bar(id)));
                }
            })
            .with_navigation_handler(crate::overlay::allow_navigation)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_devtools(cfg!(debug_assertions))
            .with_html(HTML)
            .build(&popup::Handle(hwnd))
            .expect("bar webview");
        slots.lock().unwrap_or_else(|e| e.into_inner()).push(Slot {
            id,
            mon,
            ..Default::default()
        });
        BarWin {
            id,
            hwnd,
            view,
            loaded: false,
            pending: vec![],
            suppressed: false,
            phase: Phase::Idle,
            slots,
            geom: Geom::default(),
            morphing: false,
            launch_until: None,
            bridge: false,
            morph_since: None,
            peeking: false,
            voicing: false,
            osd_until: None,
            hint: true,
            always: false,
            docked: false,
            panel: 0.0,
            panel_left: 0.0,
            panel_w: 0.0,
            mon,
            _win: Window(hwnd),
        }
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    /// The screen this bar is on.
    pub fn mon(&self) -> Mon {
        self.mon
    }

    /// The screen in the form the window helpers take.
    pub fn rect(&self) -> Rect {
        Rect {
            x: self.mon.x,
            y: self.mon.y,
            w: self.mon.w,
            h: self.mon.h,
        }
    }

    /// Open, opening or waiting to open: a bar that follows the pointer stays on its screen meanwhile.
    pub fn is_busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// Changes this bar's entry for the hover thread.
    fn slot(&self, f: impl FnOnce(&mut Slot)) {
        let mut list = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = list.iter_mut().find(|s| s.id == self.id) {
            f(s);
        }
    }

    /// The bar moves to another screen, or its screen changed size or scale: the window is laid out again there.
    pub fn set_monitor(&mut self, mon: Mon) {
        if mon != self.mon {
            self.mon = mon;
            self.slot(|s| s.mon = mon);
            self.layout();
            self.emit_state();
        }
    }

    /// Keep the bar open for the keyboard (or stop).
    pub fn hold(&self, on: bool) {
        self.slot(|s| s.hold = on);
    }

    /// Open the bar at once, without the ring (a click on the pill, the keyboard).
    pub fn click_open(&self) {
        self.slot(|s| s.click = true);
    }

    /// A click inside the open bar.
    pub fn interact(&self) {
        self.slot(|s| s.interact = true);
    }

    /// Takes a new config (mode, theme, modules), lays the window out and keeps it ready.
    pub fn apply(&mut self, cfg: &BarConfig) {
        self.always = cfg.mode == BarMode::Always;
        self.hint = cfg.indicator;
        self.panel = 0.0;
        self.slot(|s| s.panel = 0.0);
        self.morphing = false;
        self.bridge = false;
        self.peeking = false;
        if !self.always {
            self.release_strip();
        }
        self.phase = if self.always {
            Phase::Open
        } else {
            Phase::Idle
        };
        self.layout();
        self.emit(
            "bar-config",
            &serde_json::to_value(cfg).unwrap_or(Value::Null),
        );
        self.emit_state();
        self.show();
    }

    /// Tells the page whether the bar is open.
    fn emit_state(&mut self) {
        if self.phase == Phase::Open {
            self.emit("bar-open", &Value::Null);
        } else {
            self.emit("bar-close", &Value::Null);
        }
    }

    /// The window spans the top of its screen and keeps its size. In Always mode the strip is reserved on that screen too.
    fn layout(&mut self) {
        let (mon, scale) = (self.rect(), self.mon.scale);
        if self.always {
            if !self.docked {
                topbar::appbar_register(self.hwnd);
                self.docked = true;
            }
            topbar::appbar_reserve_top(self.hwnd, mon, (BAR_RESERVE_H * scale).round() as i32);
        }
        topbar::place(
            self.hwnd,
            Rect {
                x: mon.x,
                y: mon.y,
                w: mon.w,
                h: ((WINDOW_H + MAX_PANEL_H) * scale).round() as i32,
            },
        );
        self.update_region();
    }

    /// The window width in logical pixels.
    fn width(&self) -> f64 {
        self.mon.w as f64 / self.mon.scale
    }

    /// Sets the visible and clickable area for the current phase.
    fn update_region(&mut self) {
        let scale = self.mon.scale;
        let width = self.width();
        let max_h = WINDOW_H + MAX_PANEL_H;
        let clamp = |l: f64, t: f64, r: f64, b: f64| {
            (
                (l.clamp(0.0, width) * scale).floor() as i32,
                (t.clamp(0.0, max_h) * scale).floor() as i32,
                (r.clamp(0.0, width) * scale).ceil() as i32,
                (b.clamp(0.0, max_h) * scale).ceil() as i32,
            )
        };
        let g = self.geom;
        let cx = width / 2.0;
        // The compact pill at the top centre, with room for it to swell a little while it waits.
        let (cl, cw) = if g.compact.1 > 0.0 {
            g.compact
        } else {
            (cx - 50.0, 100.0)
        };
        let ch = if g.compact_h > 0.0 {
            g.compact_h
        } else {
            COMPACT_H
        };
        // Only a hair around the pill: everything beside it must stay clickable for the apps underneath.
        let compact = (cl - 3.0, 0.0, cl + cw + 3.0, ch + 3.0);
        let (ol, ow) = if g.open.1 > 0.0 {
            g.open
        } else {
            (cx - 280.0, 560.0)
        };
        let open = (
            ol - ISLAND_MARGIN,
            0.0,
            ol + ow + ISLAND_MARGIN,
            WINDOW_H + self.panel,
        );
        // While the island grows or folds it sweeps between the two, so everything from one to the other stays visible.
        let sweep = (
            compact.0.min(open.0),
            0.0,
            compact.2.max(open.2),
            // The bridge reaches 8 px past the bar's strip to meet the window, plus the few pixels its spring may overshoot.
            open.3
                .max(compact.3)
                .max(if self.bridge { WINDOW_H + 12.0 } else { 0.0 }),
        );
        let area = |r: (f64, f64, f64, f64)| clamp(r.0, r.1, r.2, r.3);
        let rects = match self.phase {
            // Never empty: a window whose whole area is clipped away may be treated as hidden and stop drawing.
            Phase::Idle
                if !self.hint
                    && !self.morphing
                    && !self.peeking
                    && !self.voicing
                    && self.osd_until.is_none()
                    && self.launch_until.is_none() =>
            {
                vec![clamp(cx - 1.0, 0.0, cx + 1.0, 1.0)]
            }
            Phase::Idle if self.morphing => vec![area(sweep)],
            Phase::Idle | Phase::Waiting => vec![area(compact)],
            Phase::Open if self.morphing => vec![area(sweep)],
            // A card under the bar: the bar and the card are clickable, the empty strip beside the card is not.
            Phase::Open if self.panel > 0.0 && self.panel_w > 0.0 => {
                let bar = (ol - ISLAND_MARGIN, 0.0, ol + ow + ISLAND_MARGIN, WINDOW_H);
                let card = (
                    self.panel_left - ISLAND_MARGIN,
                    52.0,
                    self.panel_left + self.panel_w + ISLAND_MARGIN,
                    WINDOW_H + self.panel,
                );
                vec![area(bar), area(card)]
            }
            Phase::Open => vec![area(open)],
        };
        popup::set_region(self.hwnd, &rects);
    }

    /// Gives the reserved strip back to the desktop.
    fn release_strip(&mut self) {
        if self.docked {
            topbar::appbar_remove(self.hwnd);
            self.docked = false;
        }
    }

    /// The pointer rests on the time: the waiting animation starts on the pill.
    pub fn ring(&mut self) {
        self.phase = Phase::Waiting;
        self.update_region();
        self.emit("bar-ring", &json!({ "ms": RING_MS }));
    }

    /// Fluid island: the pointer touches the compact pill (or leaves it). The page peeks or settles; the pill stays visible and
    /// clickable until it has settled again.
    pub fn peek(&mut self, on: bool) {
        // Settling back never sweeps: the clickable area goes straight back to the pill.
        self.peeking = on;
        self.update_region();
        self.emit("bar-peek", &json!({ "on": on }));
    }

    /// A volume key was pressed: the island shows the level for a moment.
    pub fn osd(&mut self) {
        let was = self.osd_until.is_some();
        self.osd_until = Some(Instant::now() + Duration::from_millis(1900));
        if !was {
            self.update_region();
        }
    }

    /// The voice is on the island (or has left it).
    pub fn voice(&mut self, on: bool) {
        if self.voicing != on {
            self.voicing = on;
            self.update_region();
        }
    }

    /// A window is opening out of the island: the island reaches down to its top edge while it grows, so for a moment the strip under
    /// it is drawn too.
    pub fn launch(&mut self, kind: &str) {
        if self.phase != Phase::Open {
            self.bridge = true;
            self.start_morph();
            self.update_region();
        }
        self.emit("bar-launch", &json!({ "kind": kind }));
    }

    /// A window that came out of the island went back into it.
    pub fn receive(&mut self) {
        self.emit("bar-launch", &json!({ "kind": "in" }));
    }

    /// How wide the closed island is now (logical pixels): a window coming out of it starts this wide.
    pub fn compact_w(&self) -> f64 {
        if self.geom.compact.1 > 0.0 {
            self.geom.compact.1
        } else {
            100.0
        }
    }

    /// An app was started from this bar: the island shows it opening for at most `ms` more.
    pub fn app_launch(&mut self, ms: u64) {
        let was = self.launch_until.is_some();
        self.launch_until = Some(Instant::now() + Duration::from_millis(ms));
        if !was {
            self.update_region();
        }
    }

    /// The app opened, failed or was given up on: the island keeps showing it only for the page's last beat.
    pub fn app_launched(&mut self, ms: u64) {
        if self.launch_until.is_some() {
            self.launch_until = Some(Instant::now() + Duration::from_millis(ms));
        }
    }

    pub fn cancel_ring(&mut self) {
        self.phase = Phase::Idle;
        self.update_region();
        self.emit("bar-ring-cancel", &Value::Null);
    }

    /// The bar unfolds, centred, and starts taking the mouse.
    pub fn open(&mut self) {
        self.phase = Phase::Open;
        self.start_morph();
        self.update_region();
        self.emit("bar-open", &Value::Null);
    }

    /// The bar folds away and only the compact pill stays. In Always mode there is nothing to fold: the bar stays open.
    pub fn close(&mut self) {
        if self.always {
            self.phase = Phase::Open;
            self.update_region();
            self.emit_state();
            return;
        }
        self.phase = Phase::Idle;
        self.panel = 0.0;
        self.start_morph();
        self.update_region();
        self.emit("bar-close", &Value::Null);
    }

    /// The page reported where things are: the clickable area and the hover thread follow.
    pub fn set_geom(&mut self, g: Geom) {
        self.geom = g;
        self.slot(|s| s.geom = g);
        self.update_region();
    }

    /// The island finished growing or folding: the clickable area shrinks to the shape it settled in.
    pub fn settled(&mut self) {
        self.morph_since = None;
        if self.morphing {
            self.morphing = false;
            self.bridge = false;
            self.update_region();
        }
    }

    fn start_morph(&mut self) {
        self.morphing = true;
        self.morph_since = Some(Instant::now());
    }

    /// A grow or fold the page never reported as finished (a page that missed a frame, motion off) must not leave the whole sweep
    /// covering the apps underneath: after a while it counts as settled.
    pub fn expire_morph(&mut self) {
        if self.osd_until.is_some_and(|t| Instant::now() > t) {
            self.osd_until = None;
            self.update_region();
        }
        if self.launch_until.is_some_and(|t| Instant::now() > t) {
            self.launch_until = None;
            self.update_region();
        }
        if self
            .morph_since
            .is_some_and(|t| t.elapsed() > Duration::from_millis(1500))
        {
            self.settled();
        }
    }

    /// A drop-down panel under the bar opened or closed (`h` logical pixels, 0 for closed): the clickable area grows or shrinks.
    pub fn set_panel(&mut self, h: f64, left: f64, width: f64) {
        let h = h.clamp(0.0, MAX_PANEL_H);
        self.slot(|s| s.panel = h);
        let moved = (self.panel_left - left).abs() > 0.5 || (self.panel_w - width).abs() > 0.5;
        self.panel_left = left;
        self.panel_w = width;
        if (self.panel - h).abs() > 0.5 || (moved && h > 0.0) {
            self.panel = h;
            if self.phase == Phase::Open {
                self.update_region();
            }
        }
    }

    /// A full screen app or game hides the bar until it ends.
    pub fn set_suppressed(&mut self, on: bool) {
        if self.suppressed != on {
            self.suppressed = on;
            if on {
                popup::hide(self.hwnd);
            } else {
                self.close();
                self.show();
            }
        }
    }

    fn show(&self) {
        if !self.suppressed {
            popup::show(self.hwnd);
        }
    }

    /// Switched off or quitting.
    pub fn remove(&mut self) {
        self.always = false;
        self.release_strip();
        self.close();
        popup::hide(self.hwnd);
    }

    pub fn set_theme(&self, t: wry::Theme) {
        let _ = self.view.set_theme(t);
    }

    pub fn emit(&mut self, channel: &str, payload: &Value) {
        let js = format!(
            "window.__emit({},{})",
            Value::String(channel.into()),
            payload
        );
        if self.loaded {
            let _ = self.view.evaluate_script(&js);
        } else {
            self.pending.push(js);
        }
    }

    pub fn on_loaded(&mut self) {
        self.loaded = true;
        for js in std::mem::take(&mut self.pending) {
            let _ = self.view.evaluate_script(&js);
        }
    }

    pub fn resolve(&self, id: u64, value: &Value) {
        let _ = self
            .view
            .evaluate_script(&format!("window.__resolve({id},{value})"));
    }
}

impl Drop for BarWin {
    /// The strip goes back to the desktop and the hover thread forgets the bar; the page, then the window, are freed after this.
    fn drop(&mut self) {
        self.release_strip();
        let id = self.id;
        self.slots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|s| s.id != id);
    }
}
