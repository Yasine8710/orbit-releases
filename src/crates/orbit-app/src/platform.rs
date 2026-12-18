//! The few window calls that differ between Windows (WebView2, Win32) and Linux (WebKitGTK, GTK). Everything else is shared.
use tao::window::Window;
use wry::{WebView, WebViewBuilder};

/// Where the hidden recorder page is served from. It must be a secure context for `getUserMedia`: WebView2 needs the https
/// form of the custom scheme; WebKitGTK serves `orbit://` and wry registers the scheme as secure.
#[cfg(windows)]
pub const RECORDER_ORIGIN: &str = "https://orbit.localhost/";
#[cfg(target_os = "linux")]
pub const RECORDER_ORIGIN: &str = "orbit://localhost/";

/// Script added after the bridge in every page: Linux pages get system voices through Speech Dispatcher.
#[cfg(windows)]
pub const BRIDGE_EXTRA: &str = "";
#[cfg(target_os = "linux")]
pub const BRIDGE_EXTRA: &str = include_str!("../../../ui/bridge-linux-speech.js");

pub trait BuildIn {
    /// Builds the web view into the window: WebView2 with Orbit's browser switches, or WebKitGTK in tao's GTK box.
    fn build_in(self, window: &Window) -> wry::Result<WebView>;
}

impl BuildIn for WebViewBuilder<'_> {
    #[cfg(windows)]
    fn build_in(self, window: &Window) -> wry::Result<WebView> {
        use wry::WebViewBuilderExtWindows;
        self.with_additional_browser_args(crate::overlay::BROWSER_ARGS)
            .build(window)
    }

    #[cfg(target_os = "linux")]
    fn build_in(self, window: &Window) -> wry::Result<WebView> {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        // build() works on X11 only; the GTK box works on X11 and Wayland.
        let vbox = window.default_vbox().ok_or(wry::Error::MessageSender)?;
        let view = self.build_gtk(vbox)?;
        // Sound may play without a click (the read-aloud chip starts on a shortcut), like Chromium's autoplay switch.
        if let Some(s) = webkit_settings(&view) {
            use webkit2gtk::SettingsExt;
            s.set_media_playback_requires_user_gesture(false);
        }
        Ok(view)
    }
}

#[cfg(target_os = "linux")]
pub fn webkit_settings(view: &WebView) -> Option<webkit2gtk::Settings> {
    use webkit2gtk::WebViewExt;
    use wry::WebViewExtUnix;
    view.webview().settings()
}

/// Makes `prefers-color-scheme` follow the theme setting in a page.
pub fn set_view_theme(view: &WebView, window: &Window, theme: wry::Theme) {
    #[cfg(windows)]
    {
        use wry::WebViewExtWindows;
        let _ = window;
        let _ = view.set_theme(theme);
    }
    #[cfg(target_os = "linux")]
    {
        // WebKitGTK follows GTK's dark preference, which tao sets per window. GTK 3 does not read the desktop's own light or
        // dark choice, so "System" is resolved here; the theme check calls this again when the desktop switches.
        let _ = view;
        let dark = match theme {
            wry::Theme::Dark => true,
            wry::Theme::Light => false,
            _ => crate::sys::theme::apps_use_dark(),
        };
        window.set_theme(Some(if dark {
            tao::window::Theme::Dark
        } else {
            tao::window::Theme::Light
        }));
    }
}

/// Shows a window and gives it the keyboard.
pub fn activate(window: &Window) {
    window.set_visible(true);
    #[cfg(windows)]
    window.set_focus();
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::{Cast, GtkWindowExt, WidgetExt};
        use tao::platform::unix::WindowExtUnix;
        let w = window.gtk_window();
        w.show_all();
        // Orbit hears its shortcut on its own X connection, so GTK knows no recent user action. Asked without a time, GNOME
        // refuses the focus ("Orbit chat is ready") and the typing goes to the app underneath.
        let time = w
            .window()
            .and_then(|g| g.downcast::<gdkx11::X11Window>().ok())
            .map(|g| gdkx11::functions::x11_get_server_time(&g))
            .unwrap_or(0);
        w.present_with_time(time);
    }
}

/// The window has the keyboard. While one of Orbit's shortcuts is held, GTK reports its windows as not focused (the key is
/// grabbed), so on X11 the window manager is asked instead.
pub fn is_focused(window: &Window) -> bool {
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::{Cast, WidgetExt};
        use tao::platform::unix::WindowExtUnix;
        let x11 = window
            .gtk_window()
            .window()
            .and_then(|g| g.downcast::<gdkx11::X11Window>().ok());
        if let Some(g) = x11 {
            return crate::sys::keys::grab_foreground() as u64 == g.xid();
        }
    }
    window.is_focused()
}

/// Title bar and frame colors of a normal window (Settings, Chat). Mica exists on Windows 11 only.
/// Orbit's icon on a window. On Windows the taskbar shows the big icon (#103): tao clears it unless it is given.
pub fn with_app_icon(b: tao::window::WindowBuilder) -> tao::window::WindowBuilder {
    let icon = image::load_from_memory(include_bytes!("../../../ui/assets/icon.png"))
        .ok()
        .and_then(|i| {
            let i = i.to_rgba8();
            let (w, h) = i.dimensions();
            tao::window::Icon::from_rgba(i.into_raw(), w, h).ok()
        });
    #[cfg(windows)]
    let b = {
        use tao::platform::windows::WindowBuilderExtWindows;
        b.with_taskbar_icon(icon.clone())
    };
    b.with_window_icon(icon)
}

pub fn style_window(window: &Window, dark: bool, mica: bool) {
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowExtWindows;
        crate::sys::theme::style_window(window.hwnd(), dark, mica);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = mica;
        window.set_theme(Some(if dark {
            tao::window::Theme::Dark
        } else {
            tao::window::Theme::Light
        }));
    }
}
