//! An overlay window: a frameless, transparent, topmost, non-activating host for one WebView2 page.
use crate::Ev;
use base64::Engine;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Win {
    Ring,
    Card,
    Settings,
    Flash,
    Manual,
    Chat,
    Tutorial,
    Speech,
    Recorder,
    Region(u8),
    Agent,
}

const BRIDGE: &str = include_str!("../../../ui/bridge.js");
const VAZIRMATN_WOFF2: &[u8] = include_bytes!("../../../ui/assets/fonts/Vazirmatn[wght].woff2");

/// Chromium switches for the one shared WebView2 environment (a second environment would be a whole second browser process tree).
/// Sound may play without a click (the read-aloud chip starts on a shortcut). No `--use-fake-ui-for-media-stream`: it grants the
/// microphone and the camera to every page before any permission handler runs.
pub const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --disable-background-timer-throttling --disable-renderer-backgrounding";

static UI_PRELUDE: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

fn font_prelude() -> &'static str {
    static FONT_JS: OnceLock<String> = OnceLock::new();
    FONT_JS.get_or_init(|| {
        let b64 = base64::engine::general_purpose::STANDARD.encode(VAZIRMATN_WOFF2);
        format!("window.__ORBIT_FONT_B64 = \"{b64}\";")
    })
}

/// Sets the interface language every window created from now on starts with.
pub fn set_ui_lang(lang: orbit_core::i18n::UiLang) {
    let table = orbit_core::i18n::table_json(lang);
    let mut js = format!(
        "window.__UI = Object.assign({{lang:\"{}\",rtl:{}}}, {});",
        lang.code(),
        lang.is_rtl(),
        table
    );
    if lang == orbit_core::i18n::UiLang::Fa {
        js.push('\n');
        js.push_str(font_prelude());
    }
    *UI_PRELUDE.write().unwrap() = js;
}

/// The bridge script with the interface strings (and Vazirmatn font for `fa`) in front of it.
pub fn bridge_script() -> String {
    format!("{}\n{}", UI_PRELUDE.read().unwrap(), BRIDGE)
}

/// Windows only ever show their own bundled page: any navigation elsewhere is refused (Orbit's hardening).
pub fn allow_navigation(url: String) -> bool {
    url.starts_with("about:") || url.starts_with("data:")
}

/// F-87: no window gets a permission (camera, location, notifications...). Only the recorder has its own rule, for the microphone.
pub fn deny_permission(_: wry::PermissionKind) -> wry::PermissionResponse {
    wry::PermissionResponse::Deny
}

pub struct Overlay {
    pub window: Window,
    pub view: WebView,
    hwnd: HWND,
    loaded: Arc<AtomicBool>,
    pending: Vec<String>,
    pub visible: bool,
}

impl Overlay {
    pub fn new(
        target: &EventLoopWindowTarget<Ev>,
        proxy: EventLoopProxy<Ev>,
        ctx: &mut WebContext,
        which: Win,
        html: &str,
        size: (f64, f64),
    ) -> Overlay {
        let window = WindowBuilder::new()
            .with_title("Orbit")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(true)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_focused(false)
            .with_visible(false)
            .with_undecorated_shadow(false)
            .with_inner_size(LogicalSize::new(size.0, size.1))
            .build(target)
            .expect("overlay window");
        let hwnd = HWND(window.hwnd() as _);
        let ipc = proxy.clone();
        let load = proxy;
        let view = WebViewBuilder::new_with_web_context(ctx)
            .with_additional_browser_args(BROWSER_ARGS)
            .with_transparent(true)
            .with_initialization_script(bridge_script())
            .with_ipc_handler(move |req| {
                let _ = ipc.send_event(Ev::Ipc(which, req.into_body()));
            })
            .with_on_page_load_handler(move |ev, _| {
                if matches!(ev, wry::PageLoadEvent::Finished) {
                    let _ = load.send_event(Ev::Loaded(which));
                }
            })
            .with_navigation_handler(crate::overlay::allow_navigation) // a window never leaves its own page
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_permission_handler(crate::overlay::deny_permission)
            .with_devtools(cfg!(debug_assertions))
            .with_html(html)
            .build(&window)
            .expect("webview");
        Overlay {
            window,
            view,
            hwnd,
            loaded: Arc::new(AtomicBool::new(false)),
            pending: vec![],
            visible: false,
        }
    }

    /// The page finished loading: deliver what was emitted before the listeners existed.
    pub fn on_loaded(&mut self) {
        self.loaded.store(true, Ordering::SeqCst);
        for js in std::mem::take(&mut self.pending) {
            let _ = self.view.evaluate_script(&js);
        }
    }

    /// Runs a script in the page (after load, if it is still loading).
    pub fn eval(&mut self, js: &str) {
        if self.loaded.load(Ordering::SeqCst) {
            let _ = self.view.evaluate_script(js);
        } else {
            self.pending.push(js.to_string());
        }
    }

    /// Sends an event to the page, like `webContents.send` did.
    pub fn emit(&mut self, channel: &str, payload: &Value) {
        let js = format!(
            "window.__emit({},{})",
            Value::String(channel.into()),
            payload
        );
        if self.loaded.load(Ordering::SeqCst) {
            let _ = self.view.evaluate_script(&js);
        } else {
            self.pending.push(js);
        }
    }

    /// Resolves a page-side `call`. Used by the Settings window in Phase 2.
    #[allow(dead_code)]
    pub fn resolve(&self, id: u64, value: &Value) {
        let _ = self
            .view
            .evaluate_script(&format!("window.__resolve({id},{value})"));
    }

    fn set_noactivate(&self, on: bool) {
        // SAFETY: hwnd belongs to this process's live window. tao resets extended styles, so they are applied right before every show.
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let bits = (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize;
            let flags = if on {
                ex | bits
            } else {
                ex & !(WS_EX_NOACTIVATE.0 as isize) | WS_EX_TOOLWINDOW.0 as isize
            };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, flags);
        }
    }

    /// Shows the window above everything without taking focus.
    pub fn show(&mut self) {
        self.set_noactivate(true);
        // SAFETY: Win32 calls on this process's own window.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.visible = true;
    }

    /// The window takes no mouse input; clicks go to the app underneath.
    pub fn click_through(&self) {
        let _ = self.window.set_ignore_cursor_events(true);
    }

    /// Shows the window and gives it the keyboard (the paste box).
    pub fn show_focused(&mut self) {
        self.set_noactivate(false);
        // SAFETY: Win32 calls on this process's own window.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOW);
        }
        self.window.set_focus();
        let _ = self.view.focus();
        self.visible = true;
    }

    pub fn hide(&mut self) {
        // SAFETY: Win32 call on this process's own window.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.window.set_visible(false);
        self.visible = false;
    }

    /// Lets the window take the keyboard (the follow-up input) or gives that up again.
    pub fn set_focusable(&self, on: bool) {
        self.set_noactivate(!on);
        if on {
            self.window.set_focus();
            let _ = self.view.focus();
        }
    }

    pub fn is_focused(&self) -> bool {
        self.window.is_focused()
    }

    /// Moves and resizes in physical pixels, only when something changed, so following never flickers.
    pub fn set_bounds(&self, x: i32, y: i32, w: u32, h: u32) {
        let pos = self.window.outer_position().ok();
        let size = self.window.inner_size();
        if pos != Some(PhysicalPosition::new(x, y)) {
            self.window.set_outer_position(PhysicalPosition::new(x, y));
        }
        if size != PhysicalSize::new(w, h) {
            self.window.set_inner_size(PhysicalSize::new(w, h));
        }
    }

    pub fn height(&self) -> u32 {
        self.window.inner_size().height
    }
}
