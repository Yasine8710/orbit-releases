//! Screenshot and Screen text: the user drags an area of any display. A screenshot goes to the clipboard (and, if the setting is
//! on, to Pictures\Orbit); screen text is read by Windows' own OCR and then offered to the usual actions. Nothing here reaches
//! a provider until the user picks an action on that text, and neither the picture nor the text is ever logged.
//! Ported from `region-select.ts` and the screen-tool part of `main.ts`.
use crate::overlay::{Overlay, Win};
use crate::pipeline::{Popup, Shared};
use crate::sys::ocr::{recognize_text, OcrResult};
use crate::sys::shots::{capture_all, Shot};
use crate::sys::{clipboard, paths};
use crate::{App, EscOwner, Ev};
use orbit_core::region::{drag_rect, parse_drag, screenshot_name, to_image_rect, Rect, Size};
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopWindowTarget;
use tokio::sync::watch;

/// A forgotten overlay must not stay up if Esc could not be claimed.
const AUTO_CANCEL: Duration = Duration::from_secs(60);

pub type Cap = Option<watch::Receiver<Option<String>>>;

pub struct RegionSession {
    wins: Vec<(Overlay, Shot)>,
    tool: String,
    cap: Cap,
    started: Instant,
}

impl App {
    /// The pick of Screenshot or Screen text: capture every display first, then show one overlay per display.
    pub(crate) fn start_screen_tool(&mut self, id: String, cap: Cap) {
        if self.screen_tool {
            return;
        }
        self.screen_tool = true;
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let shots = capture_all();
            let _ = shared.proxy.send_event(Ev::ScreensGrabbed(id, cap, shots));
        });
    }

    pub(crate) fn screens_grabbed(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        id: String,
        cap: Cap,
        shots: Vec<Shot>,
    ) {
        let action = if id == "ocr" {
            "Screen text"
        } else {
            "Screenshot"
        };
        if shots.is_empty() {
            println!("error kind={id}-capture");
            self.screen_tool = false;
            return self.show_popup(
                target,
                Popup::Error {
                    action: action.into(),
                    message: "Could not capture the screen.".into(),
                    provider: String::new(),
                    fix: false,
                },
                None,
            );
        }
        let html = include_str!("../../../ui/region-select/region.html");
        let mut wins = vec![];
        for (i, shot) in shots.into_iter().enumerate() {
            let s = shot.scale;
            let mut w = Overlay::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                Win::Region(i as u8),
                html,
                (shot.width as f64 / s, shot.height as f64 / s),
            );
            w.set_bounds(shot.x, shot.y, shot.width, shot.height);
            w.show();
            wins.push((w, shot));
        }
        self.region = Some(RegionSession {
            wins,
            tool: id,
            cap,
            started: Instant::now(),
        });
        self.claim_escape(EscOwner::Region);
        self.update_ticking();
    }

    pub(crate) fn region_loaded(&mut self, i: u8) {
        if let Some(s) = self.region.as_mut() {
            if let Some((w, _)) = s.wins.get_mut(i as usize) {
                w.on_loaded();
            }
        }
    }

    pub(crate) fn region_ipc(&mut self, i: u8, msg: &Value) {
        match msg["ch"].as_str().unwrap_or("") {
            "region-cancel" => self.region_end(None),
            "region-done" => {
                let Some(s) = self.region.as_ref() else {
                    return;
                };
                let Some((_, shot)) = s.wins.get(i as usize) else {
                    return;
                };
                let Some(drag) = parse_drag(&msg["a"][0]) else {
                    return;
                };
                let Some(rect) = drag_rect(drag.a, drag.b, drag.view) else {
                    return;
                }; // a stray click: the overlay stays for another try
                let img = Size {
                    width: shot.width as f64,
                    height: shot.height as f64,
                };
                let Some(px) = to_image_rect(rect, drag.view, img) else {
                    return;
                };
                let cropped =
                    shot.crop(px.x as u32, px.y as u32, px.width as u32, px.height as u32);
                self.region_end(cropped);
            }
            _ => {}
        }
    }

    /// Closes every overlay and hands the result (a picture, or None when cancelled) to the tool.
    pub(crate) fn region_end(&mut self, shot: Option<Shot>) {
        let Some(s) = self.region.take() else { return };
        self.release_escape(EscOwner::Region);
        let (tool, cap) = (s.tool, s.cap);
        drop(s.wins);
        self.update_ticking();
        let shared = self.shared.clone();
        self.rt.spawn(finish_tool(shared, tool, cap, shot));
    }

    pub(crate) fn region_tick(&mut self, now: Instant) {
        if self
            .region
            .as_ref()
            .is_some_and(|s| now.duration_since(s.started) >= AUTO_CANCEL)
        {
            self.region_end(None);
        }
    }
}

fn say(shared: &Shared, action: &str, message: &str) {
    shared.send_popup(Popup::Notice {
        action: action.into(),
        message: message.into(),
    });
}

fn fail(shared: &Shared, action: &str, message: &str) {
    shared.send_popup(Popup::Error {
        action: action.into(),
        message: message.into(),
        provider: String::new(),
        fix: false,
    });
}

async fn finish_tool(shared: Arc<Shared>, id: String, cap: Cap, shot: Option<Shot>) {
    let action = if id == "ocr" {
        "Screen text"
    } else {
        "Screenshot"
    };
    let Some(shot) = shot else {
        let _ = shared.proxy.send_event(Ev::ScreenToolDone);
        return; // cancelled
    };
    let Some(png) = shot.to_png() else {
        fail(&shared, action, "Could not capture the screen.");
        let _ = shared.proxy.send_event(Ev::ScreenToolDone);
        return;
    };
    if id == "screenshot" {
        // The ring may still be restoring the clipboard it borrowed to read the selection.
        if let Some(mut rx) = cap {
            while rx.borrow().is_none() && rx.changed().await.is_ok() {}
        }
        let s2 = shot.clone();
        let copied = tokio::task::spawn_blocking(move || {
            clipboard::set_image(&s2.rgba, s2.width, s2.height, &png)
        })
        .await
        .unwrap_or(false);
        let _ = copied;
        let mut note = "Screenshot copied to the clipboard.".to_string();
        let save = shared.store.load_settings().save_screenshots;
        if save {
            note = match save_png(&shot) {
                true => "Screenshot copied to the clipboard and saved in Pictures/Orbit.".into(),
                false => "Screenshot copied to the clipboard, but it could not be saved to Pictures/Orbit.".into(),
            };
        }
        println!("action=screenshot save={save}");
        say(&shared, action, &note);
    } else {
        say(&shared, action, "Reading text from the screen...");
        let read = tokio::task::spawn_blocking(move || recognize_text(&png))
            .await
            .unwrap_or(OcrResult::Failed);
        let (ok, chars) = match &read {
            OcrResult::Text(t) => (true, t.chars().count()),
            _ => (false, 0),
        };
        println!("action=ocr ok={ok} chars={chars}"); // never the text
        match read {
            OcrResult::NoEngine => fail(&shared, action, "Text recognition is not available. Add a language with text recognition in Windows Settings, Time & language."),
            OcrResult::Failed => fail(&shared, action, "Could not read the text in that area."),
            OcrResult::Text(t) if t.is_empty() => say(&shared, action, "No text found in that area."),
            OcrResult::Text(t) => {
                let _ = shared.proxy.send_event(Ev::ClosePopup);
                let _ = shared.proxy.send_event(Ev::ShowRingWithText(t)); // the usual actions, on this text
            }
        }
    }
    let _ = shared.proxy.send_event(Ev::ScreenToolDone);
}

fn save_png(shot: &Shot) -> bool {
    let (Some(dir), Some(png)) = (paths::pictures().map(|p| p.join("Orbit")), shot.to_png()) else {
        return false;
    };
    let now = crate::sys::time::local_now();
    std::fs::create_dir_all(&dir).is_ok()
        && std::fs::write(
            dir.join(screenshot_name(now.0, now.1, now.2, now.3, now.4, now.5)),
            png,
        )
        .is_ok()
}

#[allow(dead_code)]
fn _rect_used(_: Rect) {}
