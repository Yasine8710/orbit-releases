//! Selection read through UI Automation, no clipboard. Runs on one dedicated COM thread.
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// Some apps (Notepad on Windows 11) report the desktop window as focused.
const DESKTOP_CLASS: &str = "#32769";
const SEARCH_NODES: usize = 600;
const SEARCH_BUDGET: Duration = Duration::from_millis(300);

enum Req {
    Selection(Sender<String>),
    SelectionAt(i32, i32, Sender<String>),
    PasswordAt(i32, i32, Sender<bool>),
    PasswordFocus(Sender<bool>),
    QuickPasswordCheck(i32, i32, Sender<bool>),
}

pub struct Uia {
    tx: Sender<Req>,
}

impl Default for Uia {
    fn default() -> Self {
        Self::new()
    }
}

/// A password box, or anything we cannot read, counts as a password box: the caller then refuses to touch it.
/// Browsers build their accessibility tree only once something asks for it, so the first answers can be empty:
/// ask again a few times before giving up.
fn settled(get: impl Fn() -> Option<bool>) -> bool {
    for _ in 0..5 {
        if let Some(v) = get() {
            return v;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    true
}

fn element_is_password(el: windows::core::Result<IUIAutomationElement>) -> Option<bool> {
    // SAFETY: UIA property read on this thread's own object.
    el.ok()
        .and_then(|e| unsafe { e.CurrentIsPassword() }.ok())
        .map(|b| b.as_bool())
}

impl Uia {
    /// Starts the COM thread. The first request pays for creating the automation engine; call `read` once early to warm it.
    pub fn new() -> Uia {
        let (tx, rx): (Sender<Req>, Receiver<Req>) = channel();
        std::thread::Builder::new()
            .name("orbit-uia".into())
            .spawn(move || {
                // SAFETY: COM is initialised on this thread only and every UIA object stays on it.
                let auto: Option<IUIAutomation> = unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
                };
                for req in rx {
                    match req {
                        Req::Selection(reply) => {
                            let _ = reply.send(
                                auto.as_ref()
                                    .map(|a| read_selection(a, None))
                                    .unwrap_or_default(),
                            );
                        }
                        Req::SelectionAt(x, y, reply) => {
                            let _ = reply.send(
                                auto.as_ref()
                                    .map(|a| read_selection(a, Some((x, y))))
                                    .unwrap_or_default(),
                            );
                        }
                        Req::PasswordAt(x, y, reply) => {
                            // SAFETY: UIA calls on this thread's own objects.
                            let r =
                                auto.as_ref()
                                    .map(|a| {
                                        settled(|| {
                                            element_is_password(unsafe {
                                                a.ElementFromPoint(
                                                    windows::Win32::Foundation::POINT { x, y },
                                                )
                                            })
                                        })
                                    })
                                    .unwrap_or(true);
                            let _ = reply.send(r);
                        }
                        Req::PasswordFocus(reply) => {
                            // SAFETY: UIA calls on this thread's own objects.
                            let r = auto
                                .as_ref()
                                .map(|a| {
                                    settled(|| {
                                        element_is_password(unsafe { a.GetFocusedElement() })
                                    })
                                })
                                .unwrap_or(true);
                            let _ = reply.send(r);
                        }
                        Req::QuickPasswordCheck(x, y, reply) => {
                            // SAFETY: UIA calls on this thread's own objects; single-shot non-blocking check.
                            let is_pw = auto.as_ref().is_some_and(|a| {
                                element_is_password(unsafe { a.GetFocusedElement() }) == Some(true)
                                    || element_is_password(unsafe {
                                        a.ElementFromPoint(windows::Win32::Foundation::POINT {
                                            x,
                                            y,
                                        })
                                    }) == Some(true)
                            });
                            let _ = reply.send(is_pw);
                        }
                    }
                }
            })
            .expect("uia thread");
        Uia { tx }
    }

    /// The selected text of the focused control, or "" when unsupported, empty, a password box, or slower than `timeout`.
    pub fn read(&self, timeout: Duration) -> String {
        let (rtx, rrx) = channel();
        if self.tx.send(Req::Selection(rtx)).is_err() {
            return String::new();
        }
        rrx.recv_timeout(timeout).unwrap_or_default()
    }

    /// Reads selection near `(x, y)` (checking focused element, ancestor chain from `(x, y)`, and foreground BFS).
    /// Retries once quickly if the first probe wakes up a browser's accessibility tree.
    pub fn read_at(&self, x: i32, y: i32, timeout: Duration) -> String {
        let started = Instant::now();
        let once = |wait: Duration| -> String {
            let (rtx, rrx) = channel();
            if self.tx.send(Req::SelectionAt(x, y, rtx)).is_err() {
                return String::new();
            }
            rrx.recv_timeout(wait).unwrap_or_default()
        };
        let first = once(timeout);
        if !first.trim().is_empty() {
            return first;
        }
        let elapsed = started.elapsed();
        if elapsed + Duration::from_millis(80) < timeout {
            std::thread::sleep(Duration::from_millis(70));
            return once(timeout.saturating_sub(started.elapsed()));
        }
        String::new()
    }

    /// Single-shot check returning `true` only when the focused element or element at `(x, y)` explicitly reports `IsPassword = true`.
    pub fn is_explicitly_password(&self, x: i32, y: i32, timeout: Duration) -> bool {
        let (rtx, rrx) = channel();
        if self.tx.send(Req::QuickPasswordCheck(x, y, rtx)).is_err() {
            return false;
        }
        rrx.recv_timeout(timeout).unwrap_or(false)
    }

    /// Whether the element under the physical-pixel point is a password box (true also when unknown).
    pub fn password_at(&self, x: i32, y: i32) -> bool {
        let (rtx, rrx) = channel();
        if self.tx.send(Req::PasswordAt(x, y, rtx)).is_err() {
            return true;
        }
        rrx.recv_timeout(Duration::from_secs(8)).unwrap_or(true)
    }

    /// Whether the element with keyboard focus is a password box (true also when unknown).
    pub fn password_focused(&self) -> bool {
        let (rtx, rrx) = channel();
        if self.tx.send(Req::PasswordFocus(rtx)).is_err() {
            return true;
        }
        rrx.recv_timeout(Duration::from_secs(8)).unwrap_or(true)
    }
}

fn selection_of(el: &IUIAutomationElement) -> String {
    // SAFETY: UIA calls on this thread's own objects.
    unsafe {
        if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
            return String::new();
        }
        let Ok(p) = el.GetCurrentPattern(UIA_TextPatternId) else {
            return String::new();
        };
        let Ok(tp) = p.cast::<IUIAutomationTextPattern>() else {
            return String::new();
        };
        let Ok(ranges) = tp.GetSelection() else {
            return String::new();
        };
        let n = ranges.Length().unwrap_or(0);
        let mut parts = Vec::new();
        for i in 0..n {
            if let Ok(r) = ranges.GetElement(i) {
                if let Ok(t) = r.GetText(100_000) {
                    parts.push(t.to_string());
                }
            }
        }
        let text = parts.join("\n");
        if text.trim().is_empty() {
            String::new()
        } else {
            text
        }
    }
}

fn has_text_pattern(el: &IUIAutomationElement) -> bool {
    // SAFETY: UIA property read on this thread's own object.
    unsafe {
        el.GetCurrentPropertyValue(UIA_IsTextPatternAvailablePropertyId)
            .ok()
            .and_then(|v| bool::try_from(&v).ok())
            .unwrap_or(false)
    }
}

fn selection_from_focus(auto: &IUIAutomation) -> String {
    // SAFETY: UIA calls on this thread's own objects.
    unsafe {
        let Ok(e) = auto.GetFocusedElement() else {
            return String::new();
        };
        let class = e
            .CurrentClassName()
            .map(|c| c.to_string())
            .unwrap_or_default();
        if class == DESKTOP_CLASS {
            return String::new();
        }
        selection_of(&e)
    }
}

fn selection_from_point(
    auto: &IUIAutomation,
    walker: &IUIAutomationTreeWalker,
    x: i32,
    y: i32,
) -> String {
    // SAFETY: UIA calls on this thread's own objects.
    unsafe {
        let Ok(mut cur) = auto.ElementFromPoint(windows::Win32::Foundation::POINT { x, y }) else {
            return String::new();
        };
        // Walk up from the element under the mouse pointer: in browsers, Document/TextPattern sits above the clicked span.
        for _ in 0..14 {
            if has_text_pattern(&cur) {
                let r = selection_of(&cur);
                if !r.is_empty() {
                    return r;
                }
            }
            let Ok(parent) = walker.GetParentElement(&cur) else {
                break;
            };
            cur = parent;
        }
        String::new()
    }
}

fn selection_from_foreground(auto: &IUIAutomation, walker: &IUIAutomationTreeWalker) -> String {
    // SAFETY: UIA calls on this thread's own objects; the foreground handle is only passed back to UIA.
    unsafe {
        let h = GetForegroundWindow();
        if h == HWND::default() {
            return String::new();
        }
        let Ok(root) = auto.ElementFromHandle(h) else {
            return String::new();
        };
        let started = Instant::now();
        let mut q = VecDeque::from([root]);
        let mut seen = 0;
        while let Some(x) = q.pop_front() {
            if seen >= SEARCH_NODES || started.elapsed() >= SEARCH_BUDGET {
                break;
            }
            seen += 1;
            if has_text_pattern(&x) {
                let r = selection_of(&x);
                if !r.is_empty() {
                    return r;
                }
            }
            let mut c = walker.GetFirstChildElement(&x).ok();
            while let Some(child) = c {
                c = walker.GetNextSiblingElement(&child).ok();
                q.push_back(child);
            }
        }
        String::new()
    }
}

fn read_selection(auto: &IUIAutomation, pt: Option<(i32, i32)>) -> String {
    let focused = selection_from_focus(auto);
    if !focused.is_empty() {
        return focused;
    }
    // SAFETY: UIA call on this thread's own object.
    let Ok(walker) = (unsafe { auto.ControlViewWalker() }) else {
        return String::new();
    };
    if let Some((x, y)) = pt {
        let at_pt = selection_from_point(auto, &walker, x, y);
        if !at_pt.is_empty() {
            return at_pt;
        }
    }
    selection_from_foreground(auto, &walker)
}
