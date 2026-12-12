//! Read aloud: the chip that follows the pointer and the engines behind it. Ported from `speech.ts`.
//! Audio is fetched here (the key never reaches a page) and handed to the chip page as bytes; Windows voices speak from the page.
use crate::overlay::{Overlay, Win};
use crate::pipeline::Shared;
use crate::{App, EscOwner, Ev};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use orbit_core::settings::TtsProvider;
use orbit_core::speech_text::{chunk_text, detect_lang};
use orbit_providers::tts::{
    synthesize_gemini, synthesize_openai, GEMINI_BASE, GEMINI_CHUNK_PLAN, OPENAI_CHUNK_MAX,
    OPENAI_URL,
};
use orbit_providers::{CancellationToken, ErrorKind};
use orbit_win::screen;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopWindowTarget;

const W: f64 = 264.0;
const H: f64 = 72.0;
const ERROR_MS: u64 = 2500;

/// One clip being made.
type Clip = tokio::task::JoinHandle<Result<Vec<u8>, orbit_providers::ProviderError>>;

#[derive(Default)]
pub struct SpeechState {
    pub win: Option<Overlay>,
    pub speaking: bool,
    pub hide_at: Option<Instant>,
    pub job: Option<CancellationToken>,
    pub job_id: u64,
    /// A result card is open at the pointer, so the chip waits above it instead of covering it.
    pub above: bool,
}

impl App {
    fn ensure_chip(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if self.speech.win.is_none() {
            let html = include_str!("../../../ui/speech/speech.html");
            let w = Overlay::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                Win::Speech,
                html,
                (W, H),
            );
            w.click_through();
            self.speech.win = Some(w);
        }
    }

    pub(crate) fn chip_place(&mut self) {
        if self.island_live() {
            // The island shows the voice: the chip keeps playing the sound but is kept off screen.
            if let Some(c) = self.speech.win.as_ref() {
                c.set_bounds(-32000, -32000, W as u32, H as u32);
            }
            return;
        }
        let (cx, cy) = screen::cursor();
        let m = screen::monitor_at(cx, cy);
        let s = m.scale;
        let (w, h) = ((W * s).round(), (H * s).round());
        let x = (cx + 12.0 * s).clamp(m.work.x, (m.work.x + m.work.w - w).max(m.work.x));
        let want_y = if self.speech.above {
            cy - h - 12.0 * s
        } else {
            cy + 12.0 * s
        };
        let y = want_y.clamp(m.work.y, (m.work.y + m.work.h - h).max(m.work.y));
        if let Some(c) = self.speech.win.as_ref() {
            c.set_bounds(x.round() as i32, y.round() as i32, w as u32, h as u32);
        }
    }

    /// Shows the chip, sticks it to the pointer (the tick keeps it there), then lets the caller send its first message.
    fn chip_reveal(&mut self) {
        self.chip_place();
        if let Some(c) = self.speech.win.as_mut() {
            c.show();
        }
        self.update_ticking();
    }

    pub(crate) fn chip_hide_now(&mut self) {
        self.island_voice(&json!({"mode": "end"}));
        self.speech.hide_at = None;
        if let Some(c) = self.speech.win.as_mut() {
            c.hide();
        }
        self.update_ticking();
    }

    pub(crate) fn is_speaking(&self) -> bool {
        self.speech.speaking
    }

    /// Starts a read-aloud session on the chip: registers Esc, claims the job and returns its token.
    fn speech_open(&mut self) -> (u64, CancellationToken) {
        self.speech.hide_at = None;
        if let Some(j) = self.speech.job.take() {
            j.cancel();
        }
        self.speech.speaking = true;
        self.claim_escape(EscOwner::Speech);
        self.chip_place();
        let ctl = CancellationToken::new();
        self.speech.job = Some(ctl.clone());
        self.speech.job_id += 1;
        (self.speech.job_id, ctl)
    }

    /// What the chip shows, shown on the island instead while Orbit Bar's island is on: only the state, never the audio or the text
    /// being read.
    pub(crate) fn island_voice(&mut self, payload: &Value) {
        if !self.island_live() {
            return;
        }
        let mode = payload["mode"].as_str().unwrap_or("");
        let lite = json!({"mode": mode, "label": payload["label"], "error": payload["error"], "level": payload["level"]});
        if let Some(b) = self.main_bar() {
            if mode != "level" {
                b.voice(mode != "end");
            }
            b.emit("bar-voice", &lite);
        }
    }

    fn chip_emit(&mut self, payload: Value) {
        self.island_voice(&payload);
        if let Some(c) = self.speech.win.as_mut() {
            c.emit("speech-play", &payload);
        }
    }

    /// Sends one text to the chosen engine. Returns false when there is nothing to read.
    fn speech_play(
        &mut self,
        job: u64,
        ctl: &CancellationToken,
        text: &str,
        voice: &str,
        rate: f64,
    ) -> bool {
        let engine = self.shared.store.load_settings().tts_provider;
        let limits: Vec<usize> = match engine {
            TtsProvider::Openai => vec![OPENAI_CHUNK_MAX],
            TtsProvider::Gemini => GEMINI_CHUNK_PLAN.to_vec(),
            TtsProvider::System => vec![],
        };
        let chunks = chunk_text(text, &limits);
        if chunks.is_empty() {
            return false;
        }
        if engine == TtsProvider::System {
            self.chip_emit(json!({"mode": "system", "chunks": chunks, "voice": voice, "rate": rate, "lang": detect_lang(text)}));
        } else {
            let (shared, voice, ctl) = (self.shared.clone(), voice.to_string(), ctl.clone());
            self.rt.spawn(play_cloud(
                shared,
                job,
                chunks,
                voice,
                rate,
                ctl,
                engine == TtsProvider::Gemini,
            ));
        }
        true
    }

    /// Reads text aloud: OpenAI or Gemini neural voices, Windows voices if chosen in Settings. Never logs the text.
    pub(crate) fn speak(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        text: &str,
        voice: &str,
        rate: f64,
        above: bool,
    ) {
        if chunk_text(text, &[]).is_empty() {
            return;
        }
        self.speech.above = above;
        self.ensure_chip(target);
        let (job, ctl) = self.speech_open();
        self.chip_reveal();
        self.speech_play(job, &ctl, text, voice, rate);
    }

    /// Translates first (the chip says so), then reads the translation. Esc cancels at either stage.
    pub(crate) fn speak_translated(&mut self, target: &EventLoopWindowTarget<Ev>, text: String) {
        self.speech.above = false;
        self.ensure_chip(target);
        let (job, ctl) = self.speech_open();
        self.chip_reveal();
        self.chip_emit(json!({"mode": "status", "label": "Translating"}));
        let shared = self.shared.clone();
        self.rt.spawn(crate::pipeline::translate_for_speech(
            shared, job, ctl, text,
        ));
    }

    /// The translation is back: read it, or say why not.
    pub(crate) fn speech_text_ready(&mut self, job: u64, result: Result<String, String>) {
        if job != self.speech.job_id || !self.speech.speaking {
            return;
        }
        let Some(ctl) = self.speech.job.clone() else {
            return;
        };
        match result {
            Err(m) => self.chip_emit(json!({"mode": "error", "error": m})),
            Ok(text) => {
                let cfg = self.shared.store.load_settings();
                if !self.speech_play(job, &ctl, &text, &cfg.voice, cfg.rate) {
                    self.chip_emit(json!({"mode": "error", "error": "Nothing to read."}));
                }
            }
        }
    }

    /// A message from a cloud-voice task, ignored if that job is no longer the current one.
    pub(crate) fn speech_message(&mut self, job: u64, channel: &'static str, payload: Value) {
        if job != self.speech.job_id || !self.speech.speaking {
            return;
        }
        if let Some(c) = self.speech.win.as_mut() {
            c.emit(channel, &payload);
        }
    }

    pub(crate) fn stop_speaking(&mut self) {
        if !self.speech.speaking {
            return;
        }
        self.speech.speaking = false;
        if let Some(j) = self.speech.job.take() {
            j.cancel();
        }
        self.release_escape(EscOwner::Speech);
        if let Some(c) = self.speech.win.as_mut() {
            c.emit("speech-stop", &Value::Null);
        }
        self.chip_hide_now();
    }

    /// The chip, lent to voice commands: shown at the pointer without a read-aloud job. A read in progress is stopped first.
    pub(crate) fn chip_show(&mut self, target: &EventLoopWindowTarget<Ev>, payload: Value) {
        if self.speech.speaking {
            self.stop_speaking();
        }
        self.ensure_chip(target);
        self.speech.hide_at = None;
        self.chip_reveal();
        self.chip_emit(payload);
    }

    /// Changes what the shown chip says, or feeds its level meter.
    pub(crate) fn chip_send(&mut self, payload: Value) {
        self.chip_emit(payload);
    }

    pub(crate) fn chip_hide(&mut self) {
        if !self.speech.speaking {
            self.chip_hide_now(); // never take down a read-aloud that started meanwhile
        }
    }

    /// Shows a failure on the chip for a moment.
    pub(crate) fn chip_error(&mut self, target: &EventLoopWindowTarget<Ev>, message: &str) {
        self.chip_show(target, json!({"mode": "error", "error": message}));
        self.speech.hide_at = Some(Instant::now() + Duration::from_millis(ERROR_MS));
    }

    pub(crate) fn speech_ipc(&mut self, msg: &Value) {
        if msg["ch"] != "speech-done" || !self.speech.speaking {
            return;
        }
        self.speech.speaking = false;
        self.release_escape(EscOwner::Speech);
        // On failure the chip shows the reason for a moment before it goes away.
        if msg["a"][0]["ok"] == Value::Bool(true) {
            self.chip_hide_now();
        } else {
            self.speech.hide_at = Some(Instant::now() + Duration::from_millis(ERROR_MS));
        }
    }

    pub(crate) fn speech_tick(&mut self, now: Instant) {
        if self.speech.win.as_ref().is_some_and(|c| c.visible) {
            if self.speech.hide_at.is_some_and(|t| now >= t) {
                self.chip_hide_now();
            } else {
                self.chip_place();
            }
        }
    }
}

/// Fetches audio chunk by chunk (the key never reaches a page) and queues it for playback.
async fn play_cloud(
    shared: Arc<Shared>,
    job: u64,
    chunks: Vec<String>,
    voice: String,
    rate: f64,
    ctl: CancellationToken,
    gemini: bool,
) {
    let send = |channel: &'static str, p: Value| {
        if !ctl.is_cancelled() {
            let _ = shared.proxy.send_event(Ev::Speech(job, channel, p));
        }
    };
    let key = shared.store.key(if gemini { "gemini" } else { "openai" });
    // A cloud voice needs a few seconds for the first clip; say so instead of showing "Reading aloud" over silence.
    send(
        "speech-play",
        json!({"mode": "status", "label": "Preparing voice"}),
    );
    let client = reqwest::Client::new();
    // Two clips are always in flight: the next one is made while the current one plays, so there is no gap between them.
    let mut jobs: Vec<Option<Clip>> = (0..chunks.len()).map(|_| None).collect();
    let start = |i: usize, jobs: &mut [Option<Clip>]| {
        if i >= chunks.len() || jobs[i].is_some() {
            return;
        }
        let (c, text, key, voice, ctl) = (
            client.clone(),
            chunks[i].clone(),
            key.clone(),
            voice.clone(),
            ctl.clone(),
        );
        jobs[i] = Some(tokio::spawn(async move {
            if gemini {
                synthesize_gemini(&c, GEMINI_BASE, &text, key.as_deref(), &voice, &ctl).await
            } else {
                synthesize_openai(&c, OPENAI_URL, &text, key.as_deref(), &voice, &ctl).await
            }
        }));
    };
    start(0, &mut jobs);
    start(1, &mut jobs);
    for i in 0..chunks.len() {
        let Some(h) = jobs[i].take() else { return };
        let data = match h.await {
            Ok(Ok(d)) => d,
            Ok(Err(e)) => {
                if ctl.is_cancelled() || e.kind == ErrorKind::Cancelled {
                    return;
                }
                return send("speech-play", json!({"mode": "error", "error": e.message}));
            }
            Err(_) => {
                return send(
                    "speech-play",
                    json!({"mode": "error", "error": "Could not read aloud."}),
                )
            }
        };
        start(i + 2, &mut jobs);
        if i == 0 {
            send("speech-play", json!({"mode": "audio", "rate": rate}));
        }
        send(
            "speech-audio",
            json!({"data": B64.encode(&data), "last": i == chunks.len() - 1}),
        );
    }
}
