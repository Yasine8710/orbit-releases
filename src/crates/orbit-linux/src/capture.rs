//! Selection capture and replace on X11, and on Wayland through XWayland (the desktop shares the selections with it).
//! First the PRIMARY selection, which holds the selected text without touching the clipboard, but only when the app in
//! front owns it (else it is an old selection from another app). Else Ctrl+C with the clipboard saved and restored, as on
//! Windows. PRIMARY first also keeps Ctrl+C away from terminals, where it stops the running program.
use crate::clipboard;
use crate::keys;
use crate::uia::Uia;
use crate::x11::x;
use crate::xsel::sel;
use std::time::{Duration, Instant};
use x11rb::protocol::xproto::AtomEnum;

const POLL: Duration = Duration::from_millis(25);
const TIMEOUT: Duration = Duration::from_millis(600);
/// Longest wait for the app to fetch a pasted answer before the clipboard is put back.
const PASTE_WAIT: Duration = Duration::from_millis(600);
/// After the app fetched it, a moment more for apps that ask for a second format.
const PASTE_SETTLE: Duration = Duration::from_millis(50);

/// Same shape as on Windows. The floating selection button is Windows only, so Linux never finds a selection here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionProbe {
    Password,
    Text(String),
    Empty,
}

#[derive(Default)]
pub struct Capture {
    pub uia: Uia,
}

impl Capture {
    pub fn new() -> Capture {
        Capture::default()
    }

    /// Opens the X connection and starts the selection thread now, so the first capture does not pay for it.
    pub fn warm_up(&self) {
        let _ = sel();
        let _ = keys::is_down(0x11);
    }

    /// Returns the selected text, or "" if nothing could be captured.
    /// Windows only for now: Linux hides the floating selection button.
    pub fn probe_selection_at(&self, _x: i32, _y: i32) -> SelectionProbe {
        SelectionProbe::Empty
    }

    pub fn capture_selection(&self) -> String {
        // A Wayland app's PRIMARY reaches X through the desktop, which owns it for every such app: it may be another app's.
        let wayland_app = crate::wayland::active() && crate::wayland::front_window() == 0;
        if !wayland_app {
            if let Some(t) = primary_of_front_app() {
                return t;
            }
        }
        // Every terminal puts its selection in PRIMARY, and Ctrl+C would stop the running program.
        if front_is_terminal() {
            return match wayland_app {
                true => primary_text().unwrap_or_default(),
                false => String::new(), // it owned PRIMARY if anything were selected
            };
        }
        let saved = clipboard::snapshot();
        clipboard::clear();
        keys::send_copy();
        let deadline = Instant::now() + TIMEOUT;
        let mut out = String::new();
        while Instant::now() < deadline {
            if let Some(t) = clipboard::read_text() {
                out = t;
                break;
            }
            std::thread::sleep(POLL);
        }
        clipboard::restore(&saved);
        out
    }

    /// Pastes `text` over the still-selected text in the focused app, then restores the clipboard once the app has it.
    pub fn replace_selection(&self, text: &str) {
        let saved = clipboard::snapshot();
        let before = sel().map(|s| s.served()).unwrap_or(0);
        clipboard::set_text(text);
        keys::send_paste();
        let deadline = Instant::now() + PASTE_WAIT;
        while Instant::now() < deadline && sel().is_some_and(|s| s.served() == before) {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(PASTE_SETTLE);
        clipboard::restore(&saved);
    }
}

/// The PRIMARY selection's text, if the window in front belongs to the X client that owns it.
fn primary_of_front_app() -> Option<String> {
    let s = sel()?;
    let owner = s.owner(AtomEnum::PRIMARY.into())?;
    if !same_client(owner, front(), s.resource_mask()) || is_chromium(&x()?.name(owner)) {
        return None;
    }
    primary_text()
}

fn primary_text() -> Option<String> {
    clipboard::read_text_of(sel()?, AtomEnum::PRIMARY.into()).filter(|t| !t.trim().is_empty())
}

/// The app window the user was in. On Wayland Orbit may hold the keyboard by now, so it is the one noted at the shortcut.
fn front() -> u32 {
    if crate::wayland::active() {
        crate::wayland::front_window()
    } else {
        keys::grab_foreground() as u32
    }
}

/// Chrome, Edge and every Electron app own selections through a window with this name. They put a selected password in PRIMARY
/// (other toolkits do not) but refuse to copy it, so they are always read with Ctrl+C.
fn is_chromium(owner_name: &str) -> bool {
    owner_name.eq_ignore_ascii_case("chromium clipboard")
}

pub(crate) fn front_is_terminal() -> bool {
    if crate::wayland::active() && crate::wayland::front_window() == 0 {
        return crate::wayland::front_app().is_some_and(|a| is_terminal(&a));
    }
    x().is_some_and(|x| is_terminal(&x.class(front())))
}

/// A terminal by its window class (`gnome-terminal-server`, `xterm`, `org.kde.konsole`, `org.gnome.Console`...).
fn is_terminal(class: &str) -> bool {
    let c = class.to_lowercase();
    [
        "term",
        "konsole",
        "console",
        "kitty",
        "alacritty",
        "ghostty",
        "tilix",
        "ptyxis",
        "urxvt",
        "yakuake",
        "guake",
        "tilda",
    ]
    .iter()
    .any(|t| c.contains(t))
}

/// X ids carry their client in the bits outside the resource mask: two windows of one app share them.
fn same_client(a: u32, b: u32, mask: u32) -> bool {
    a != 0 && b != 0 && (a & !mask) == (b & !mask)
}

#[cfg(test)]
mod tests {
    use super::{is_chromium, is_terminal, same_client};

    #[test]
    fn terminals_are_known_by_class() {
        for c in [
            "gnome-terminal-server",
            "xterm XTerm",
            "org.gnome.Console",
            "kitty",
        ] {
            assert!(is_terminal(c), "{c}");
        }
        for c in ["gedit Gedit", "Navigator firefox", "libreoffice-writer", ""] {
            assert!(!is_terminal(c), "{c}");
        }
    }

    #[test]
    fn chromium_selections_are_not_read_from_primary() {
        assert!(is_chromium("Chromium clipboard") && is_chromium("Chromium Clipboard"));
        assert!(!is_chromium("gedit") && !is_chromium(""));
    }

    #[test]
    fn windows_of_one_client_share_the_id_base() {
        let mask = 0x001f_ffff;
        assert!(same_client(0x0340_0007, 0x0340_1a2b, mask));
        assert!(!same_client(0x0340_0007, 0x0360_0007, mask));
        assert!(!same_client(0, 0, mask));
    }
}
