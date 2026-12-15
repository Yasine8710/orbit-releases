//! The Settings window: a normal window (not an overlay) hosting Orbit's own settings page.
use crate::overlay::Win;
use crate::platform::BuildIn;
use crate::Ev;
use serde_json::Value;
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder, WindowId};
use wry::{WebContext, WebView, WebViewBuilder};

const HTML: &str = include_str!("../../../ui/settings/settings.html");
const W: f64 = 780.0;
const H: f64 = 520.0;

/// The solid ground behind the page: Orbit's dark and light ground colors.
pub fn ground(dark: bool) -> (u8, u8, u8, u8) {
    if dark {
        (0x10, 0x10, 0x10, 255)
    } else {
        (0xf2, 0xf4, 0xfa, 255)
    }
}

pub struct SettingsWin {
    pub window: Window,
    view: WebView,
}

impl SettingsWin {
    pub fn new(
        target: &EventLoopWindowTarget<Ev>,
        proxy: EventLoopProxy<Ev>,
        ctx: &mut WebContext,
        dark: bool,
        ui_lang: orbit_core::i18n::UiLang,
    ) -> SettingsWin {
        let icon = image::load_from_memory(include_bytes!("../../../ui/assets/icon.png"))
            .ok()
            .and_then(|i| {
                let i = i.to_rgba8();
                let (w, h) = i.dimensions();
                tao::window::Icon::from_rgba(i.into_raw(), w, h).ok()
            });
        // Mica did not render behind the transparent page here: the window stayed white under light text in the dark theme.
        // Orbit's own no-Mica branch is used instead: a solid ground that follows the theme.
        let mica = false;
        let window = WindowBuilder::new()
            .with_title(orbit_core::i18n::tr(ui_lang, "Orbit settings", &[]))
            .with_inner_size(LogicalSize::new(W, H))
            .with_resizable(false)
            .with_minimizable(false)
            .with_maximizable(false)
            .with_transparent(mica)
            .with_window_icon(icon)
            .with_visible(false)
            .build(target)
            .expect("settings window");
        crate::platform::style_window(&window, dark, mica);
        // Centre on the monitor under the pointer.
        let (cx, cy) = crate::sys::screen::cursor();
        let m = crate::sys::screen::monitor_at(cx, cy);
        // Grow with Windows text size like the page does, but never past the screen.
        window.set_inner_size(PhysicalSize::new(
            (W * m.scale).min(m.work.w * 0.95).round() as u32,
            (H * m.scale).min(m.work.h * 0.95).round() as u32,
        ));
        let size = window.outer_size();
        window.set_outer_position(PhysicalPosition::new(
            (m.work.x + (m.work.w - size.width as f64) / 2.0) as i32,
            (m.work.y + (m.work.h - size.height as f64) / 2.0) as i32,
        ));
        let init = format!(
            "{}\n{}",
            crate::overlay::bridge_script(),
            if mica {
                "document.addEventListener('DOMContentLoaded',()=>document.documentElement.classList.add('mica'));"
            } else {
                ""
            }
        );
        let view = WebViewBuilder::new_with_web_context(ctx)
            .with_transparent(mica)
            .with_background_color(ground(dark))
            .with_initialization_script(&init)
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(Ev::Ipc(Win::Settings, req.into_body()));
            })
            .with_navigation_handler(crate::overlay::allow_navigation) // a window never leaves its own page
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_permission_handler(crate::overlay::deny_permission)
            .with_devtools(cfg!(debug_assertions))
            .with_html(HTML)
            .build_in(&window)
            .expect("settings webview");
        window.set_visible(true);
        window.set_focus();
        SettingsWin { window, view }
    }

    #[cfg(target_os = "linux")]
    pub fn eval(&self, js: &str) {
        let _ = self.view.evaluate_script(js);
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn show(&self) {
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.set_focus();
    }

    pub fn set_theme(&self, theme: wry::Theme, dark: bool) {
        crate::platform::set_view_theme(&self.view, &self.window, theme);
        let _ = self.view.set_background_color(ground(dark));
        crate::platform::style_window(&self.window, dark, false);
    }

    pub fn resolve(&self, id: u64, value: &Value) {
        let _ = self
            .view
            .evaluate_script(&format!("window.__resolve({id},{value})"));
    }
}
