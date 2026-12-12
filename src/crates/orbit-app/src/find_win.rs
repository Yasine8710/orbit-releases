//! The Find window: a borderless panel near the top of the screen where the user types or speaks a file request.
//! It takes the keyboard (unlike the ring and the card), hides on Esc or when it loses focus, and keeps its page alive
//! between uses so it opens instantly.
use crate::overlay::Win;
use crate::Ev;
use serde_json::Value;
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder, WindowId};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

const HTML: &str = include_str!("../../../ui/find/find.html");
const W: f64 = 760.0;
const H: f64 = 580.0;

pub struct FindWin {
    pub window: Window,
    view: WebView,
    loaded: bool,
    pending: Vec<String>,
}

impl FindWin {
    pub fn new(
        target: &EventLoopWindowTarget<Ev>,
        proxy: EventLoopProxy<Ev>,
        ctx: &mut WebContext,
        dark: bool,
    ) -> FindWin {
        let window = WindowBuilder::new()
            .with_title("Orbit Find")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(true)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(W, H))
            .build(target)
            .expect("find window");
        orbit_win::theme::style_window(window.hwnd(), dark, false);
        let ipc = proxy.clone();
        let view = WebViewBuilder::new_with_web_context(ctx)
            .with_additional_browser_args(crate::overlay::BROWSER_ARGS)
            .with_transparent(true)
            .with_initialization_script(crate::overlay::bridge_script())
            .with_ipc_handler(move |req| {
                let _ = ipc.send_event(Ev::Ipc(Win::Find, req.into_body()));
            })
            .with_on_page_load_handler(move |e, _| {
                if matches!(e, wry::PageLoadEvent::Finished) {
                    let _ = proxy.send_event(Ev::Loaded(Win::Find));
                }
            })
            .with_navigation_handler(crate::overlay::allow_navigation)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_devtools(cfg!(debug_assertions))
            .with_html(HTML)
            .build(&window)
            .expect("find webview");
        FindWin {
            window,
            view,
            loaded: false,
            pending: vec![],
        }
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    /// Centred horizontally near the top of the display the cursor is on.
    pub fn place(&self) {
        let (cx, cy) = orbit_win::screen::cursor();
        let m = orbit_win::screen::monitor_at(cx, cy);
        let (aw, ah) = (m.work.w / m.scale, m.work.h / m.scale);
        let w = W.min(aw - 24.0);
        let h = H.min(ah - 48.0);
        let (pw, ph) = ((w * m.scale).round(), (h * m.scale).round());
        self.window
            .set_inner_size(PhysicalSize::new(pw as u32, ph as u32));
        self.window.set_outer_position(PhysicalPosition::new(
            (m.work.x + (m.work.w - pw) / 2.0).floor() as i32,
            (m.work.y + m.work.h * 0.10).floor() as i32,
        ));
    }

    /// Orbit Bar's island is on: the window opens just under it, in the middle of the main screen, as if it came out of it.
    pub fn place_under_island(&self) {
        let (area, s) = orbit_win::screen::primary();
        let (aw, ah) = (area.w / s, area.h / s);
        let w = W.min(aw - 24.0);
        let h = H.min(ah - orbit_core::bar::WINDOW_H - 24.0);
        let (pw, ph) = ((w * s).round(), (h * s).round());
        self.window
            .set_inner_size(PhysicalSize::new(pw as u32, ph as u32));
        self.window.set_outer_position(PhysicalPosition::new(
            (area.x + (area.w - pw) / 2.0).floor() as i32,
            (area.y + (orbit_core::bar::WINDOW_H + 6.0) * s).floor() as i32,
        ));
    }

    pub fn show(&self) {
        self.window.set_visible(true);
        self.window.set_focus();
    }

    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    pub fn set_theme(&self, dark: bool) {
        orbit_win::theme::style_window(self.window.hwnd(), dark, false);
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
