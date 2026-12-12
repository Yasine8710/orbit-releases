//! The chat window: a normal resizable window. Closing only hides it, so the conversation survives until Orbit quits.
use crate::overlay::Win;
use crate::Ev;
use serde_json::Value;
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::WindowExtWindows;
use tao::window::{Window, WindowBuilder, WindowId};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

const HTML: &str = include_str!("../../../ui/chat/chat.html");
const MAX_W: f64 = 940.0;
const MAX_H: f64 = 700.0;
const MIN_W: f64 = 520.0;
const MIN_H: f64 = 420.0;

pub struct ChatWin {
    pub window: Window,
    view: WebView,
    loaded: bool,
    pending: Vec<String>,
}

impl ChatWin {
    pub fn new(
        target: &EventLoopWindowTarget<Ev>,
        proxy: EventLoopProxy<Ev>,
        ctx: &mut WebContext,
        dark: bool,
    ) -> ChatWin {
        let icon = image::load_from_memory(include_bytes!("../../../ui/assets/icon.png"))
            .ok()
            .and_then(|i| {
                let i = i.to_rgba8();
                let (w, h) = i.dimensions();
                tao::window::Icon::from_rgba(i.into_raw(), w, h).ok()
            });
        let window = WindowBuilder::new()
            .with_title("Orbit chat")
            .with_inner_size(LogicalSize::new(MAX_W, MAX_H))
            .with_min_inner_size(LogicalSize::new(MIN_W, MIN_H))
            .with_window_icon(icon)
            .with_visible(false)
            .build(target)
            .expect("chat window");
        orbit_win::theme::style_window(window.hwnd(), dark, false);
        let ev = proxy.clone();
        let view = WebViewBuilder::new_with_web_context(ctx)
            .with_additional_browser_args(crate::overlay::BROWSER_ARGS)
            .with_background_color(if dark {
                (0, 0, 0, 255)
            } else {
                (0xf2, 0xf4, 0xfa, 255)
            })
            .with_initialization_script(crate::overlay::bridge_script())
            .with_ipc_handler(move |req| {
                let _ = ev.send_event(Ev::Ipc(Win::Chat, req.into_body()));
            })
            .with_on_page_load_handler(move |e, _| {
                if matches!(e, wry::PageLoadEvent::Finished) {
                    let _ = proxy.send_event(Ev::Loaded(Win::Chat));
                }
            })
            .with_navigation_handler(crate::overlay::allow_navigation) // a window never leaves its own page
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_devtools(cfg!(debug_assertions))
            .with_html(HTML)
            .build(&window)
            .expect("chat webview");
        ChatWin {
            window,
            view,
            loaded: false,
            pending: vec![],
        }
    }

    pub fn set_theme(&self, dark: bool) {
        let _ = self
            .view
            .set_background_color(crate::settings_win::ground(dark));
        orbit_win::theme::style_window(self.window.hwnd(), dark, false);
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn is_open(&self) -> bool {
        self.window.is_visible() && self.window.is_focused()
    }

    /// The display in use: the window is sized by its work area and centred there.
    pub fn place(&self) {
        let (cx, cy) = orbit_win::screen::cursor();
        let m = orbit_win::screen::monitor_at(cx, cy);
        let (aw, ah) = (m.work.w / m.scale, m.work.h / m.scale);
        let w = (aw * 0.7).floor().clamp(MIN_W, MAX_W);
        let h = (ah * 0.8).floor().clamp(MIN_H, MAX_H);
        let (pw, ph) = ((w * m.scale).round(), (h * m.scale).round());
        self.window
            .set_inner_size(PhysicalSize::new(pw as u32, ph as u32));
        self.window.set_outer_position(PhysicalPosition::new(
            (m.work.x + (m.work.w - pw) / 2.0).floor() as i32,
            (m.work.y + (m.work.h - ph) / 2.0).floor() as i32,
        ));
    }

    /// Orbit Bar's island is on: the window opens just under it, in the middle of the main screen, as if it came out of it.
    pub fn place_under_island(&self) {
        let (area, s) = orbit_win::screen::primary();
        let (aw, ah) = (area.w / s, area.h / s);
        let w = (aw * 0.7).floor().clamp(MIN_W, MAX_W);
        let h = ((ah - orbit_core::bar::WINDOW_H - 12.0) * 0.86)
            .floor()
            .clamp(MIN_H, MAX_H);
        let (pw, ph) = ((w * s).round(), (h * s).round());
        self.window
            .set_inner_size(PhysicalSize::new(pw as u32, ph as u32));
        self.window.set_outer_position(PhysicalPosition::new(
            (area.x + (area.w - pw) / 2.0).floor() as i32,
            (area.y + (orbit_core::bar::WINDOW_H + 6.0) * s).floor() as i32,
        ));
    }

    pub fn show(&self) {
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.set_focus();
    }

    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    /// Delivers an event to the page, like `webContents.send` did.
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

    /// The page finished loading: deliver what was emitted before its listeners existed.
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
