//! Push-to-talk voice commands and chat dictation. Ported from `voice.ts` and `recorder.ts`.
//!
//! The shortcut going down opens the microphone, and it stays open only while every key of the shortcut is still held.
//! Releasing sends the recording to Gemini for a transcript; Esc cancels at any point. Nothing is ever recorded without the
//! keys held; audio and transcripts are never logged or stored.
use crate::overlay::Win;
use crate::pipeline::Popup;
use crate::platform::{BuildIn, RECORDER_ORIGIN};
use crate::sys::keys;
use crate::{App, EscOwner, Ev};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use orbit_core::settings::Settings;
use orbit_core::voice::{check_wav, held_spec, long_enough, wav_ms, MAX_RECORD_MS, MIN_AUDIO_MS};
use orbit_providers::stt::transcribe_gemini;
use orbit_providers::{CancellationToken, ErrorKind, ProviderError};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::time::{Duration, Instant};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder};
use wry::{WebContext, WebView, WebViewBuilder};

const REC_BRIDGE: &str = include_str!("../../../ui/rec-bridge.js");
const REC_HTML: &str = include_str!("../../../ui/voice/recorder.html");
/// Longest recording (30 s) plus the transcript.
const STUCK: Duration = Duration::from_secs(45);
/// The page should have the microphone open this soon after the key goes down.
const MIC_READY: Duration = Duration::from_millis(1500);
const HOLD_OFF_MAX: Duration = Duration::from_secs(5);
/// After release, how long the recorder page may take to hand over the recording.
const AUDIO_WAIT: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phase {
    #[default]
    Idle,
    Starting,
    Recording,
    Transcribing,
}

#[derive(Default)]
pub struct VoiceState {
    pub phase: Phase,
    /// The recording in progress; every end bumps it, so reports about an earlier one are ignored.
    pub attempt: u64,
    pub pressed_at: Option<Instant>,
    pub since: Option<Instant>,
    pub spec: Vec<Vec<u16>>,
    /// The press that started this recording was the computer-control shortcut.
    pub agent: bool,
    pub key: Option<String>,
    pub job: Option<CancellationToken>,
    pub audio_deadline: Option<Instant>,
    /// The shortcut is still held after an end: its key repeat must not start a new recording.
    pub blocked: bool,
    pub hold_off_until: Option<Instant>,
    /// The chat window is dictating: the recording then ends on a click, not on key-up.
    pub dictation: bool,
    pub dict_deadline: Option<Instant>,
    /// Voice commands is on in Settings, so the recorder page stays loaded between recordings.
    pub on: bool,
    /// (attempt, deadline, stage) of the "microphone did not open" guard.
    pub guard: Option<(u64, Instant, u8)>,
    pub rec: Option<RecorderWin>,
}

/// The hidden page that records. It is the only window allowed the microphone.
pub struct RecorderWin {
    _window: Window,
    view: WebView,
    /// WebKit registers a custom protocol once per context, and this page is rebuilt often: each gets its own, kept until
    /// its page is gone.
    #[cfg(target_os = "linux")]
    _ctx: WebContext,
    loaded: bool,
    pending: Vec<String>,
}

impl RecorderWin {
    pub fn new(
        target: &EventLoopWindowTarget<Ev>,
        proxy: EventLoopProxy<Ev>,
        ctx: &mut WebContext,
    ) -> RecorderWin {
        let window = WindowBuilder::new()
            .with_title("Orbit recorder")
            .with_visible(false)
            .with_decorations(false)
            .with_inner_size(tao::dpi::LogicalSize::new(1.0, 1.0))
            .build(target)
            .expect("recorder window");
        let ipc = proxy.clone();
        #[cfg(target_os = "linux")]
        let (_, mut own) = (ctx, WebContext::new(None));
        #[cfg(target_os = "linux")]
        let ctx = &mut own;
        let builder = WebViewBuilder::new_with_web_context(ctx);
        // The page must be a secure context, which getUserMedia needs: https://orbit.localhost on WebView2 (see RECORDER_ORIGIN).
        #[cfg(windows)]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            builder.with_https_scheme(true)
        };
        let view = builder
            .with_custom_protocol("orbit".into(), |_id, _req| {
                wry::http::Response::builder()
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(Cow::Borrowed(REC_HTML.as_bytes()))
                    .unwrap()
            })
            .with_url(format!("{RECORDER_ORIGIN}recorder.html"))
            .with_initialization_script(REC_BRIDGE)
            .with_ipc_handler(move |req| {
                let _ = ipc.send_event(Ev::Ipc(Win::Recorder, req.into_body()));
            })
            .with_on_page_load_handler(move |e, _| {
                if matches!(e, wry::PageLoadEvent::Finished) {
                    let _ = proxy.send_event(Ev::Loaded(Win::Recorder));
                }
            })
            .with_navigation_handler(|u| u.starts_with(RECORDER_ORIGIN))
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            // F-87: this hidden page is the only one that may use the microphone, and nothing else.
            .with_permission_handler(|k| match k {
                wry::PermissionKind::Microphone => wry::PermissionResponse::Allow,
                _ => wry::PermissionResponse::Deny,
            })
            .build_in(&window)
            .expect("recorder webview");
        // WebKitGTK answers getUserMedia only with media streams on; the permission handler above still decides (F-87).
        #[cfg(target_os = "linux")]
        if let Some(s) = crate::platform::webkit_settings(&view) {
            use webkit2gtk::SettingsExt;
            s.set_enable_media_stream(true);
            crate::sys::webkit::allow_hidden_microphone(&s);
        }
        RecorderWin {
            _window: window,
            view,
            #[cfg(target_os = "linux")]
            _ctx: own,
            loaded: false,
            pending: vec![],
        }
    }

    pub fn on_loaded(&mut self) {
        self.loaded = true;
        for js in std::mem::take(&mut self.pending) {
            let _ = self.view.evaluate_script(&js);
        }
    }

    fn emit(&mut self, channel: &str, payload: &Value) {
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
}

fn mic_text(reason: &str) -> &'static str {
    match reason {
        "nomic" => "No microphone found.",
        "blocked" => "Microphone access is blocked. Check Windows Settings, Privacy, Microphone.",
        _ => "Could not use the microphone.",
    }
}

impl App {
    /// True from the key going down until the transcript is back; the other shortcuts stay out of the way meanwhile.
    pub(crate) fn voice_busy(&self) -> bool {
        self.voice.phase != Phase::Idle
    }

    fn ensure_recorder(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if self.voice.rec.is_none() {
            self.voice.rec = Some(RecorderWin::new(target, self.proxy.clone(), &mut self.web));
        }
    }

    /// Voice commands were turned on (the recorder page loads now, so the first press is quick) or off (it is torn down).
    pub(crate) fn set_voice_enabled(&mut self, target: &EventLoopWindowTarget<Ev>, on: bool) {
        self.voice.on = on;
        if on {
            self.ensure_recorder(target);
        } else {
            self.voice_cancel();
            self.voice.rec = None;
        }
    }

    fn start_recording(&mut self, target: &EventLoopWindowTarget<Ev>, id: u64) {
        self.ensure_recorder(target);
        if let Some(r) = self.voice.rec.as_mut() {
            r.emit("voice-rec-start", &json!(id));
        }
    }

    fn stop_recording(&mut self, send: bool) {
        if let Some(r) = self.voice.rec.as_mut() {
            r.emit("voice-rec-stop", &json!(send));
        }
    }

    /// Back to idle: microphone request withdrawn by the caller, chip and Esc released, anything in flight forgotten.
    fn voice_finish(&mut self) {
        self.voice.attempt += 1;
        self.voice.phase = Phase::Idle;
        if let Some(j) = self.voice.job.take() {
            j.cancel();
        }
        self.voice.audio_deadline = None;
        self.voice.key = None;
        self.voice.dictation = false;
        self.voice.dict_deadline = None;
        self.voice.guard = None;
        self.release_escape(EscOwner::Voice);
        self.chip_hide();
        self.voice.blocked = true; // hold off until the keys are up: a key state that never reads "up" must not lock the shortcut for good
        self.voice.hold_off_until = Some(Instant::now() + HOLD_OFF_MAX);
        if !self.voice.on {
            self.voice.rec = None; // dictation can run with Voice commands off: leave no microphone page behind
        }
        #[cfg(target_os = "linux")]
        if let Some(r) = self.voice.rec.as_mut() {
            // WebKit opens the microphone once per load of a hidden page; the next recording needs a fresh one.
            r.loaded = false;
            let _ = r.view.reload();
        }
        self.update_ticking();
    }

    /// Ends the recording without sending anything. Esc, a too-short press and every failure come through here.
    pub(crate) fn voice_cancel(&mut self) {
        if self.voice.phase == Phase::Idle {
            return;
        }
        self.stop_recording(false);
        self.voice_finish();
    }

    fn voice_fail(&mut self, target: &EventLoopWindowTarget<Ev>, message: &str) {
        let dictating = self.voice.dictation;
        self.stop_recording(false);
        self.voice_finish();
        if dictating {
            self.chat_dictation(json!({"kind": "error", "message": message}));
        } else {
            self.chip_error(target, message);
        }
    }

    fn chat_dictation(&mut self, payload: Value) {
        if let Some(c) = self.chat.as_mut() {
            c.emit("chat-dictation", &payload);
        }
    }

    /// The shortcut went down. `accelerator` is the one that is registered, so we know which keys to watch.
    pub(crate) fn press_voice(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        accelerator: &str,
        agent: bool,
    ) {
        if self.voice.phase != Phase::Idle && self.voice.since.is_some_and(|s| s.elapsed() > STUCK)
        {
            self.stop_recording(false);
            self.voice_finish(); // a recording that never ended: start over
        }
        if self.voice.phase != Phase::Idle || self.voice.blocked {
            return;
        }
        let Some(spec) = held_spec(accelerator) else {
            return;
        };
        self.voice.phase = Phase::Starting;
        self.voice.since = Some(Instant::now());
        self.voice.attempt += 1;
        let my = self.voice.attempt;
        self.voice.spec = spec;
        self.voice.agent = agent;
        self.voice.pressed_at = Some(Instant::now());
        // Speech to text is Gemini's; without its key the microphone never opens.
        let Some(key) = self.shared.store.key("gemini") else {
            self.voice_finish();
            let e = ProviderError::new(ErrorKind::NoKey, "No API key set. Add one in Settings.");
            crate::pipeline::show_failure(&self.shared, &e, "voice", "Google Gemini");
            return;
        };
        self.voice.key = Some(key);
        self.claim_escape(EscOwner::Voice);
        self.start_recording(target, my);
        self.voice.guard = Some((my, Instant::now() + MIC_READY, 0));
        self.update_ticking();
    }

    /// The chat window's microphone button. False when another recording is in progress. Never records without this call.
    pub(crate) fn start_dictation(&mut self, target: &EventLoopWindowTarget<Ev>) -> bool {
        if self.voice.phase != Phase::Idle {
            return false;
        }
        self.voice.phase = Phase::Starting;
        self.voice.since = Some(Instant::now());
        self.voice.attempt += 1;
        let my = self.voice.attempt;
        self.voice.spec = vec![];
        self.voice.agent = false;
        self.voice.pressed_at = Some(Instant::now());
        self.voice.dictation = true;
        let Some(key) = self.shared.store.key("gemini") else {
            self.voice_finish();
            self.chat_dictation(json!({"kind": "error", "message": "No API key set. Add a Google Gemini key in Settings to use the microphone."}));
            return true;
        };
        self.voice.key = Some(key);
        self.start_recording(target, my);
        self.voice.guard = Some((my, Instant::now() + MIC_READY, 0));
        self.voice.dict_deadline = Some(Instant::now() + Duration::from_millis(MAX_RECORD_MS));
        self.update_ticking();
        true
    }

    /// The second click: stop listening and transcribe. A click before the microphone is open or after a blip of sound just cancels.
    pub(crate) fn stop_dictation(&mut self) {
        if !self.voice.dictation {
            return;
        }
        let ms = self
            .voice
            .pressed_at
            .map(|p| p.elapsed().as_millis() as u64)
            .unwrap_or(0);
        if self.voice.phase != Phase::Recording || !long_enough(ms) {
            return self.voice_cancel();
        }
        self.voice.phase = Phase::Transcribing;
        self.voice.dict_deadline = None;
        self.stop_recording(true);
        self.voice.audio_deadline = Some(Instant::now() + AUDIO_WAIT);
    }

    /// Esc, a closed window or a new chat: drop the recording, say nothing.
    pub(crate) fn cancel_dictation(&mut self) {
        if self.voice.dictation {
            self.voice_cancel();
        }
    }

    fn released(&mut self) {
        let ms = self
            .voice
            .pressed_at
            .map(|p| p.elapsed().as_millis() as u64)
            .unwrap_or(0);
        if self.voice.phase != Phase::Recording || !long_enough(ms) {
            return self.voice_cancel(); // let go too early, or before the microphone was even open
        }
        self.voice.phase = Phase::Transcribing;
        self.chip_send(json!({"mode": "status", "label": "Transcribing", "cancel": true}));
        self.stop_recording(true); // the page stops the microphone first, then sends what it heard
        self.voice.audio_deadline = Some(Instant::now() + AUDIO_WAIT);
    }

    /// Everything the voice feature does on a tick: watch the keys, and the guards and deadlines.
    pub(crate) fn voice_tick(&mut self, target: &EventLoopWindowTarget<Ev>, now: Instant) {
        if self.voice.blocked
            && (self.voice.spec.is_empty()
                || !keys::held(
                    &self
                        .voice
                        .spec
                        .iter()
                        .map(|g| g.as_slice())
                        .collect::<Vec<_>>(),
                )
                || self.voice.hold_off_until.is_some_and(|t| now >= t))
        {
            self.voice.blocked = false;
            self.voice.hold_off_until = None;
        }
        if matches!(self.voice.phase, Phase::Starting | Phase::Recording) && !self.voice.dictation {
            let held = keys::held(
                &self
                    .voice
                    .spec
                    .iter()
                    .map(|g| g.as_slice())
                    .collect::<Vec<_>>(),
            ); // a dead state reads "not held": the microphone closes rather than stay open
            let pressed = self
                .voice
                .pressed_at
                .map(|p| now.duration_since(p))
                .unwrap_or_default();
            if !held || pressed >= Duration::from_millis(MAX_RECORD_MS) {
                return self.released();
            }
        }
        if self.voice.dictation && self.voice.dict_deadline.is_some_and(|t| now >= t) {
            self.voice.dict_deadline = None;
            self.stop_dictation();
        }
        if let Some(t) = self.voice.audio_deadline {
            if now >= t && self.voice.phase == Phase::Transcribing {
                self.voice.audio_deadline = None;
                return self.voice_fail(target, "Could not record.");
            }
        }
        // The microphone page can be hung, crashed or stuck waiting for the device. Rebuild it once, then say so.
        if let Some((my, at, stage)) = self.voice.guard {
            if now >= at {
                if my != self.voice.attempt || self.voice.phase != Phase::Starting {
                    self.voice.guard = None;
                } else if stage == 0 {
                    self.voice.rec = None;
                    self.ensure_recorder(target);
                    self.start_recording(target, my);
                    self.voice.guard = Some((my, now + MIC_READY * 2, 1));
                } else {
                    self.voice.guard = None;
                    self.voice_fail(target, "The microphone was not ready. Try again.");
                }
            }
        }
    }

    /// Messages from the recorder page. Only that page can send them.
    pub(crate) fn recorder_ipc(&mut self, target: &EventLoopWindowTarget<Ev>, msg: &Value) {
        let id = msg["a"][0].as_u64().unwrap_or(0);
        if id != self.voice.attempt {
            return; // a report about an earlier recording
        }
        match msg["ch"].as_str().unwrap_or("") {
            "voice-rec-ready" => {
                if self.voice.phase != Phase::Starting {
                    return;
                }
                self.voice.phase = Phase::Recording;
                self.voice.guard = None;
                if self.voice.dictation {
                    self.chat_dictation(json!({"kind": "ready"}));
                } else {
                    self.chip_show(target, json!({"mode": "listen"}));
                }
            }
            "voice-rec-level" => {
                if self.voice.phase != Phase::Recording {
                    return;
                }
                let level = msg["a"][1].as_f64().unwrap_or(0.0).clamp(0.0, 1.0);
                if self.voice.dictation {
                    self.chat_dictation(json!({"kind": "level", "level": level}));
                } else {
                    self.chip_send(json!({"mode": "level", "level": level}));
                }
            }
            "voice-rec-audio" => {
                if self.voice.phase != Phase::Transcribing {
                    return;
                }
                self.voice.audio_deadline = None;
                let wav = msg["a"][1]
                    .as_str()
                    .and_then(|s| B64.decode(s).ok())
                    .unwrap_or_default();
                self.heard(target, wav);
            }
            "voice-rec-fail" if self.voice.phase != Phase::Idle => {
                let reason = msg["a"][1].as_str().unwrap_or("error").to_string();
                self.voice_fail(target, mic_text(&reason));
            }
            _ => {}
        }
    }

    fn heard(&mut self, target: &EventLoopWindowTarget<Ev>, wav: Vec<u8>) {
        if !check_wav(&wav) {
            return self.voice_fail(target, "Could not record.");
        }
        if wav_ms(&wav) < MIN_AUDIO_MS {
            return self.voice_cancel();
        }
        let ctl = CancellationToken::new();
        self.voice.job = Some(ctl.clone());
        let (shared, key, attempt) = (
            self.shared.clone(),
            self.voice.key.clone(),
            self.voice.attempt,
        );
        self.rt.spawn(async move {
            let model =
                orbit_core::settings::default_model(orbit_core::settings::ProviderId::Gemini)
                    .to_string();
            let t = std::time::Instant::now();
            let r = transcribe_gemini(&reqwest::Client::new(), &model, &wav, key.as_deref(), &ctl)
                .await;
            println!("voice transcribe_ms={}", t.elapsed().as_millis());
            let _ = shared.proxy.send_event(Ev::Transcript(attempt, r));
        });
    }

    /// The transcript is back: run it as a request, or say why not.
    pub(crate) fn transcript_done(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        attempt: u64,
        r: Result<String, ProviderError>,
    ) {
        if attempt != self.voice.attempt || self.voice.phase != Phase::Transcribing {
            return;
        }
        let (dictating, agent) = (self.voice.dictation, self.voice.agent);
        self.voice_finish();
        match r {
            Ok(text) if dictating => {
                if text.is_empty() {
                    self.chat_dictation(json!({"kind": "nothing"}));
                } else {
                    self.chat_dictation(json!({"kind": "text", "text": text}));
                }
            }
            Ok(text) if text.is_empty() => self.show_popup(
                target,
                Popup::Notice {
                    action: "Voice".into(),
                    message: "Nothing heard. Hold the shortcut, speak, then let go.".into(),
                },
                None,
            ),
            Ok(text) => self.on_voice_text(target, text, agent),
            Err(e) if dictating => {
                let m = if e.kind != ErrorKind::Cancelled {
                    e.message
                } else {
                    "Could not transcribe that.".into()
                };
                self.chat_dictation(json!({"kind": "error", "message": m}));
            }
            Err(e) => crate::pipeline::show_failure(&self.shared, &e, "voice", "Google Gemini"),
        }
    }

    /// What the spoken request becomes: a voice question, or (with computer control on) a task for the agent.
    pub(crate) fn on_voice_text(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        text: String,
        agent: bool,
    ) {
        let cfg: Settings = self.shared.store.load_settings();
        let task = if agent {
            Some(text.trim().to_string()).filter(|t| !t.is_empty())
        } else {
            orbit_core::agent::agent_task(&text)
        };
        if let Some(task) = task {
            if !cfg.agent_control {
                return self.show_popup(
                    target,
                    Popup::Notice {
                        action: "Computer control".into(),
                        message:
                            "Computer control is off. Turn it on in Settings, under Voice commands."
                                .into(),
                    },
                    None,
                );
            }
            return self.start_agent(target, task);
        }
        let shared = self.shared.clone();
        self.rt.spawn(crate::pipeline::run_voice(shared, text));
    }
}
