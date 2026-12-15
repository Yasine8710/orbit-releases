//! Linux system voices: answers the pages' speechSynthesis calls (bridge-linux-speech.js) with Speech Dispatcher.
use crate::overlay::Win;
use crate::sys::voices;
use crate::{App, Ev};
use serde_json::{json, Value};

impl App {
    /// Handles a `tts-*` message from a page; false for any other message.
    pub(crate) fn tts_ipc(&mut self, win: Win, body: &str) -> bool {
        let Ok(v) = serde_json::from_str::<Value>(body) else {
            return false;
        };
        let a = &v["a"];
        match v["ch"].as_str() {
            Some("tts-voices") => {
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let list = json!(voices::list());
                    let _ = proxy.send_event(Ev::Tts(win, format!("window.__ttsVoices({list})")));
                });
            }
            Some("tts-speak") => {
                let (id, text) = (
                    a[0].as_u64().unwrap_or(0),
                    a[1].as_str().unwrap_or("").to_owned(),
                );
                let voice = a[2].as_str().map(str::to_owned);
                let lang = a[3].as_str().map(str::to_owned);
                let rate = a[4].as_f64().unwrap_or(1.0);
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let error = voices::speak(&text, voice.as_deref(), lang.as_deref(), rate).err();
                    let _ = proxy.send_event(Ev::Tts(
                        win,
                        format!("window.__ttsEnd({id},{})", json!(error)),
                    ));
                });
            }
            Some("tts-cancel") => voices::cancel(),
            _ => return false,
        }
        true
    }

    pub(crate) fn tts_eval(&mut self, win: Win, js: &str) {
        match win {
            Win::Speech => {
                if let Some(o) = self.speech.win.as_ref() {
                    let _ = o.view.evaluate_script(js);
                }
            }
            Win::Settings => {
                if let Some(s) = self.settings.as_ref() {
                    s.eval(js);
                }
            }
            _ => {}
        }
    }
}
