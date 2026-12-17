//! Computer control (experimental). The plan is approved first, then risky steps are confirmed; Esc stops at any moment.
//! Screenshots go to Gemini on each step, which is why this only runs when the user switched Computer control on.
//! Nothing is logged or stored. Ported from `agent/run.ts` and `agent/ui.ts`.
use crate::overlay::{Overlay, Win};
use crate::pipeline::{Popup, Shared};
use crate::sys::{input, screen, shots};
use crate::{App, EscOwner, Ev, Target};
use async_trait::async_trait;
use orbit_agent::vision::{next_step, StepOpts, DEFAULT_BASE};
use orbit_agent::{run_agent, AgentDeps, AgentStatus, View};
use orbit_core::agent::{
    controls_text, describe, AgentAction, Answer, Foreground, Rect, Step, UiControl,
};
use orbit_providers::{CancellationToken, ErrorKind, ProviderError};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopWindowTarget;
use tokio::sync::oneshot;

/// Measured on a test page: about 3 px click error and 1.5 s a step; gemini-2.5-flash missed by 24-176 px.
const AGENT_MODEL: &str = "gemini-flash-lite-latest";
const RUN_CAP: Duration = Duration::from_secs(10 * 60);
/// A plan nobody answers is dropped.
const PLAN_WAIT: Duration = Duration::from_secs(60);
/// Longest wait after a step for the screen to stop changing; most steps settle in a few hundred ms.
const SETTLE: Duration = Duration::from_millis(1500);
const SETTLE_MIN: Duration = Duration::from_millis(120);
/// Longest wait for the list of the front app's controls; slower than that and a screenshot goes instead.
const CONTROLS_WAIT: Duration = Duration::from_millis(900);
const W: f64 = 460.0;
const H: f64 = 260.0;
const MAX_STEPS_SHOWN: usize = 12;

#[derive(Default)]
pub struct AgentState {
    chip: Option<Overlay>,
    ctrl: Option<CancellationToken>,
    ask: Option<oneshot::Sender<bool>>,
    enter_id: Option<u32>,
    finish_at: Option<Instant>,
}

fn view(text: &str, steps: Vec<String>, ask: bool, risky: bool, work: Option<&str>) -> Value {
    let mut v = json!({"text": text, "steps": steps, "hint": "", "ask": ask, "risky": risky});
    if let Some(w) = work {
        v["work"] = json!(w);
    }
    v
}

impl AgentState {
    pub(crate) fn finish_pending(&self) -> bool {
        self.finish_at.is_some() || self.chip.as_ref().is_some_and(|c| c.visible)
    }
}

impl App {
    pub(crate) fn agent_busy(&self) -> bool {
        self.agent.ctrl.is_some()
    }

    /// Runs one spoken task.
    pub(crate) fn start_agent(&mut self, target: &EventLoopWindowTarget<Ev>, task: String) {
        if self.agent_busy() {
            return self.show_popup(
                target,
                Popup::Notice {
                    action: "Computer control".into(),
                    message: "Computer control is already running. Press Esc to stop it.".into(),
                },
                None,
            );
        }
        println!("action=agent chars={}", task.chars().count()); // never the text
        let Some(key) = self.shared.store.key("gemini") else {
            let e = ProviderError::new(ErrorKind::NoKey, "No API key set. Add one in Settings.");
            return crate::pipeline::show_failure(
                &self.shared,
                &e,
                "Computer control",
                "Google Gemini",
            );
        };
        let ctrl = CancellationToken::new();
        self.agent.ctrl = Some(ctrl.clone());
        self.claim_escape(EscOwner::Agent);
        self.agent_render(target, view("", vec![], false, false, Some("run")));
        let shared = self.shared.clone();
        self.rt.spawn(async move {
            let cap = ctrl.clone();
            tokio::spawn(async move {
                tokio::time::sleep(RUN_CAP).await; // a run that hangs must never leave the next request ignored
                cap.cancel();
            });
            let mut deps = RealDeps {
                shared: shared.clone(),
                ctrl: ctrl.clone(),
                key,
                task: task.clone(),
                client: reqwest::Client::new(),
            };
            #[cfg(target_os = "linux")]
            let _awake = crate::sys::uia::Awake::new(); // until the run ends: apps describe their fields
            let t = Instant::now();
            let res = run_agent(&mut deps, &ctrl, SETTLE).await;
            println!(
                "agent run_ms={} status={:?}",
                t.elapsed().as_millis(),
                res.status
            );
            let _ = shared
                .proxy
                .send_event(Ev::AgentEnded(res.message, res.status == AgentStatus::Done));
        });
    }

    pub(crate) fn agent_ended(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        message: String,
        ok: bool,
    ) {
        self.agent_finish(target, ok);
        self.agent.ctrl = None;
        self.release_escape(EscOwner::Agent);
        self.show_popup(
            target,
            Popup::Notice {
                action: if ok {
                    "Computer control".into()
                } else {
                    "Computer control stopped".into()
                },
                message,
            },
            None,
        );
    }

    /// Esc while a task runs.
    pub(crate) fn agent_escape(&mut self) {
        if let Some(c) = &self.agent.ctrl {
            c.cancel();
        }
    }

    fn agent_place(&mut self) {
        let (area, s) = screen::primary();
        let s = s * screen::text_scale(); // the chip's page grows with Windows text size
        let (w, h) = ((W * s).round(), (H * s).round());
        if let Some(c) = self.agent.chip.as_ref() {
            c.set_bounds(
                (area.x + (area.w - w) / 2.0).round() as i32,
                (area.y + 8.0 * s).round() as i32,
                w as u32,
                h as u32,
            );
        }
    }

    /// Shows the chip (once its page has loaded) and puts `view` on it. The text only ever travels as JSON data.
    pub(crate) fn agent_render(&mut self, target: &EventLoopWindowTarget<Ev>, v: Value) {
        if self.agent.chip.is_none() {
            let html = include_str!("../../../ui/agent/agent.html");
            let c = Overlay::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                Win::Agent,
                html,
                (W, H),
            );
            c.click_through();
            self.agent.chip = Some(c);
        }
        self.agent.finish_at = None;
        self.agent_place();
        if let Some(c) = self.agent.chip.as_mut() {
            c.show();
            c.eval(&format!("set({v})"));
        }
        self.update_ticking();
    }

    pub(crate) fn agent_chip_loaded(&mut self) {
        if let Some(c) = self.agent.chip.as_mut() {
            c.on_loaded();
        }
    }

    /// Waits for Enter (true) or Esc (false). Enter is held only while this is open; every way out releases both keys.
    pub(crate) fn agent_ask(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        v: Value,
        tx: oneshot::Sender<bool>,
    ) {
        self.agent_resolve(false); // a new prompt replaces an unanswered one
        let Some(id) = self.reg("Enter", Target::AgentEnter) else {
            let _ = tx.send(false); // Enter taken by another app: refusing is safer than a prompt that cannot be answered
            return;
        };
        self.agent.enter_id = Some(id);
        self.agent.ask = Some(tx);
        self.claim_escape(EscOwner::AgentConfirm);
        self.agent_render(target, v);
    }

    pub(crate) fn agent_resolve(&mut self, ok: bool) {
        if let Some(id) = self.agent.enter_id.take() {
            self.unregister(id);
        }
        self.release_escape(EscOwner::AgentConfirm);
        if let Some(tx) = self.agent.ask.take() {
            let _ = tx.send(ok);
        }
    }

    /// The animation stops. On success a tick is drawn for a moment first.
    fn agent_finish(&mut self, target: &EventLoopWindowTarget<Ev>, ok: bool) {
        self.agent.finish_at = None;
        if !ok {
            return self.agent_hide();
        }
        self.agent_render(target, view("", vec![], false, false, Some("done")));
        self.agent.finish_at = Some(Instant::now() + Duration::from_millis(1100));
    }

    pub(crate) fn agent_hide(&mut self) {
        self.agent.finish_at = None;
        self.agent_resolve(false);
        if let Some(c) = self.agent.chip.as_mut() {
            c.hide();
        }
        self.update_ticking();
    }

    pub(crate) fn agent_tick(&mut self, now: Instant) {
        if self.agent.finish_at.is_some_and(|t| now >= t) {
            self.agent_hide();
        }
    }
}

/// Everything the loop touches, backed by the real screen, keyboard, mouse and model.
struct RealDeps {
    shared: Arc<Shared>,
    ctrl: CancellationToken,
    key: String,
    task: String,
    client: reqwest::Client,
}

impl RealDeps {
    async fn ask(&self, v: Value, wait: Option<Duration>) -> bool {
        let (tx, rx) = oneshot::channel();
        self.shared.send(Ev::AgentAsk(v, tx));
        let answer = async { rx.await.unwrap_or(false) };
        let ok = tokio::select! {
            _ = self.ctrl.cancelled() => false,
            r = async { match wait { Some(w) => tokio::time::timeout(w, answer).await.unwrap_or(false), None => answer.await } } => r,
        };
        if !ok {
            self.shared.send(Ev::AgentResolve);
        }
        ok
    }

    fn working(&self) {
        self.shared
            .send(Ev::AgentRender(view("", vec![], false, false, Some("run"))));
    }
}

#[async_trait]
impl AgentDeps for RealDeps {
    async fn shoot(&mut self) -> Option<(Vec<u8>, Rect)> {
        tokio::task::spawn_blocking(|| {
            let full = shots::capture_primary()?;
            let bounds = Rect {
                x: full.x as f64,
                y: full.y as f64,
                width: full.width as f64,
                height: full.height as f64,
            };
            let png = full.shrink(1280).to_png()?;
            Some((png, bounds))
        })
        .await
        .ok()
        .flatten()
    }

    async fn next(&mut self, view: View<'_>, history: &[String]) -> Result<Answer, String> {
        next_step(StepOpts {
            client: &self.client,
            base: DEFAULT_BASE,
            api_key: &self.key,
            model: AGENT_MODEL,
            task: &self.task,
            history,
            view,
            cancel: &self.ctrl,
        })
        .await
        .map_err(|e| e.message)
    }

    async fn controls(&mut self) -> Option<(String, Rect)> {
        let s = self.shared.clone();
        tokio::task::spawn_blocking(move || {
            let (area, _) = screen::primary();
            let screen = Rect {
                x: area.x,
                y: area.y,
                width: area.w,
                height: area.h,
            };
            let list: Vec<UiControl> = s
                .capture
                .uia
                .controls(CONTROLS_WAIT)
                .into_iter()
                .map(|c| UiControl {
                    kind: c.kind.into(),
                    name: c.name,
                    rect: Rect {
                        x: c.rect.0 as f64,
                        y: c.rect.1 as f64,
                        width: (c.rect.2 - c.rect.0) as f64,
                        height: (c.rect.3 - c.rect.1) as f64,
                    },
                })
                .collect();
            controls_text(&list, screen).map(|t| (t, screen))
        })
        .await
        .ok()
        .flatten()
    }

    /// Waits until two small pictures of the screen in a row look the same (a blinking caret is let through), at most `max`.
    async fn settle(&mut self, max: Duration) {
        let t = Instant::now();
        tokio::time::sleep(SETTLE_MIN).await; // the app reacts to the step first
        let mut last: Option<Vec<u8>> = None;
        while t.elapsed() < max {
            let now = tokio::task::spawn_blocking(|| {
                shots::capture_primary().map(|s| s.shrink(160).rgba)
            })
            .await
            .ok()
            .flatten();
            let (Some(a), Some(b)) = (&now, &last) else {
                last = now;
                tokio::time::sleep(Duration::from_millis(60)).await;
                continue;
            };
            if a.len() == b.len() && same_picture(a, b) {
                break;
            }
            last = now;
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        println!("agent settle_ms={}", t.elapsed().as_millis());
    }

    async fn foreground(&mut self) -> Option<Foreground> {
        tokio::task::spawn_blocking(input::foreground)
            .await
            .ok()
            .flatten()
            .map(|(process, unreadable)| Foreground {
                // Test builds only: ORBIT_AGENT_DENY lists apps a timed run must never act on (the terminal running it).
                #[cfg(debug_assertions)]
                unreadable: unreadable
                    || std::env::var("ORBIT_AGENT_DENY").is_ok_and(|d| {
                        d.split(',')
                            .any(|n| n.trim().eq_ignore_ascii_case(&process))
                    }),
                #[cfg(not(debug_assertions))]
                unreadable,
                process,
            })
    }

    // A password box, a field that cannot be read, or a silent helper all count as "password": the guard then refuses.
    async fn password_at(&mut self, x: i32, y: i32) -> bool {
        let s = self.shared.clone();
        tokio::task::spawn_blocking(move || s.capture.uia.password_at(x, y))
            .await
            .unwrap_or(true)
    }

    async fn password_focused(&mut self) -> bool {
        let s = self.shared.clone();
        tokio::task::spawn_blocking(move || s.capture.uia.password_focused())
            .await
            .unwrap_or(true)
    }

    async fn approve_plan(&mut self, first: &[Step]) -> bool {
        let mut shown: Vec<String> = first
            .iter()
            .map(|s| {
                if s.say.is_empty() {
                    describe(s)
                } else {
                    s.say.clone()
                }
            })
            .take(MAX_STEPS_SHOWN - 1)
            .collect();
        shown.push("Then it carries on by itself. Esc stops it at any time.".to_string());
        let ok = self
            .ask(view(&self.task, shown, true, false, None), Some(PLAN_WAIT))
            .await;
        if ok {
            self.working();
        }
        ok
    }

    async fn confirm(&mut self, text: &str, risky: bool) -> bool {
        let ok = self.ask(view(text, vec![], true, risky, None), None).await;
        if ok {
            self.working();
        }
        ok
    }

    async fn exec(&mut self, a: &AgentAction, at: Option<(i32, i32)>) -> String {
        match a {
            AgentAction::Click { right, double, .. } => {
                let Some((x, y)) = at else {
                    return "No target point.".into();
                };
                let _ = tokio::task::spawn_blocking(move || input::glide(x, y)).await;
                self.shared.send(Ev::FlashPointer); // brackets around the target, so the user sees where it will click
                tokio::time::sleep(Duration::from_millis(200)).await;
                let (right, count) = (*right, if *double { 2 } else { 1 });
                let _ = tokio::task::spawn_blocking(move || input::click(x, y, right, count)).await;
                String::new()
            }
            AgentAction::Type { text } => {
                let t = text.clone();
                let _ = tokio::task::spawn_blocking(move || input::type_text(&t)).await;
                String::new()
            }
            AgentAction::Key { combo } => {
                let c = combo.clone();
                tokio::task::spawn_blocking(move || input::press_key(&c))
                    .await
                    .map(|r| r.err().unwrap_or_default())
                    .unwrap_or_else(|_| "The input helper failed.".into())
            }
            AgentAction::Scroll { amount } => {
                let n = *amount;
                let _ = tokio::task::spawn_blocking(move || input::scroll(n)).await;
                String::new()
            }
            AgentAction::OpenApp { name } => {
                let name = name.clone();
                tokio::task::spawn_blocking(move || open_app(&name))
                    .await
                    .unwrap_or_else(|_| "The input helper failed.".into())
            }
            AgentAction::OpenUrl { url } => {
                if crate::sys::shell::open_url(url) {
                    String::new()
                } else {
                    "Could not open the website.".into()
                }
            }
            _ => String::new(),
        }
    }

    fn status(&mut self, _text: &str) {} // the chip shows an animation only, no words
}

/// Start or the search panel, which takes the keyboard while it is open.
fn launcher(process: &str) -> bool {
    [
        "SearchHost",
        "StartMenuExperienceHost",
        "SearchApp",
        "ShellExperienceHost",
    ]
    .iter()
    .any(|p| p.eq_ignore_ascii_case(process))
}

fn front() -> String {
    input::foreground().map(|(p, _)| p).unwrap_or_default()
}

/// Polls `ok` until it holds or `limit` passes.
fn wait_for(limit: Duration, ok: impl Fn() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < limit {
        if ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    ok()
}

/// Opens an app the way a person does: Start, its name, Enter. "" when another app came to the front.
fn open_app(name: &str) -> String {
    if let Err(e) = input::press_key("win") {
        return e;
    }
    // Type only once Start has the keyboard, or the name would land in the app behind it.
    if cfg!(windows) && !wait_for(Duration::from_secs(2), || launcher(&front())) {
        return "Start did not open.".into();
    }
    if cfg!(not(windows)) {
        std::thread::sleep(Duration::from_millis(700)); // the GNOME overview reports no app of its own
    }
    input::type_text(name);
    std::thread::sleep(Duration::from_millis(600)); // search results
    if let Err(e) = input::press_key("enter") {
        return e;
    }
    if cfg!(windows) && !wait_for(Duration::from_secs(8), || !launcher(&front())) {
        return "The app did not open.".into();
    }
    String::new()
}

/// Mean difference per byte under 1: a blinking caret or a cursor moves less than that on a 160 px picture.
fn same_picture(a: &[u8], b: &[u8]) -> bool {
    let diff: u64 = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as u64).sum();
    diff < a.len() as u64
}

#[cfg(test)]
mod tests {
    use super::same_picture;

    #[test]
    fn a_caret_blink_counts_as_settled_and_a_new_window_does_not() {
        let still = vec![200u8; 160 * 90 * 4];
        let mut caret = still.clone();
        caret[1000..1004].copy_from_slice(&[0, 0, 0, 255]);
        assert!(same_picture(&still, &caret));
        let other = vec![30u8; still.len()];
        assert!(!same_picture(&still, &other));
    }
}
