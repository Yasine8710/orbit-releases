//! Runs one task: screenshot, model, confirm, act, repeat. Always returns; every way of ending is a status.
//! Everything the loop touches is injected, so tests run it without a screen, a model or a window.
use async_trait::async_trait;
use orbit_core::agent::{
    describe, grid_to_screen, guard, stuck, AgentAction, Answer, Foreground, Rect, Step,
    MAX_REPEATS, MAX_STEPS,
};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

#[async_trait]
pub trait AgentDeps: Send {
    /// The main display as a picture shrunk for the model, with the display's rectangle in physical pixels.
    async fn shoot(&mut self) -> Option<(Vec<u8>, Rect)>;
    /// The next steps, from what the loop could see.
    async fn next(&mut self, view: View<'_>, history: &[String]) -> Result<Answer, String>;
    /// The front app's controls as lines (see `controls_text`) and the display they are placed on. None: send a picture.
    async fn controls(&mut self) -> Option<(String, Rect)> {
        None
    }
    /// After a step: wait until the screen has settled, at most `max`.
    async fn settle(&mut self, max: Duration) {
        tokio::time::sleep(max).await;
    }
    async fn foreground(&mut self) -> Option<Foreground>;
    async fn password_at(&mut self, x: i32, y: i32) -> bool;
    async fn password_focused(&mut self) -> bool;
    /// Asked once, with the first answer's steps, before anything runs.
    async fn approve_plan(&mut self, first: &[Step]) -> bool;
    /// Only called for a step the model marks irreversible (and for typing the same text twice).
    async fn confirm(&mut self, text: &str, risky: bool) -> bool;
    /// "" = done, otherwise why not.
    async fn exec(&mut self, action: &AgentAction, at: Option<(i32, i32)>) -> String;
    fn status(&mut self, text: &str);
}

/// What goes with a request: nothing (the first one), the front app's controls as text, or a screenshot.
#[derive(Debug, Clone, Copy)]
pub enum View<'a> {
    Text,
    Controls(&'a str),
    Picture(&'a [u8]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    Done,
    Failed,
    Stopped,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentResult {
    pub status: AgentStatus,
    pub message: String,
}

fn result(status: AgentStatus, message: &str) -> AgentResult {
    AgentResult {
        status,
        message: message.into(),
    }
}

/// What the model is told about a finished step. Never the typed text, which may be private.
fn history_line(a: &AgentAction) -> String {
    match a {
        AgentAction::Click { right, double, .. } => (if *double {
            "double-clicked"
        } else if *right {
            "right-clicked"
        } else {
            "clicked"
        })
        .into(),
        AgentAction::Type { .. } => "typed text".into(),
        AgentAction::Key { combo } => format!("pressed {combo}"),
        AgentAction::Scroll { amount } => (if *amount > 0 {
            "scrolled down"
        } else {
            "scrolled up"
        })
        .into(),
        AgentAction::OpenApp { name } => format!("opened {name}"),
        AgentAction::OpenUrl { .. } => "opened the website".into(),
        _ => String::new(),
    }
}

pub async fn run_agent(
    deps: &mut dyn AgentDeps,
    cancel: &CancellationToken,
    settle: Duration,
) -> AgentResult {
    let stopped = || result(AgentStatus::Stopped, "Stopped.");
    macro_rules! check {
        () => {
            if cancel.is_cancelled() {
                return stopped();
            }
        };
    }
    check!();
    let start = deps.foreground().await;
    check!();
    let Some(start) = start else {
        return result(
            AgentStatus::Refused,
            "Could not tell which app is in front.",
        );
    };
    if start.unreadable {
        return result(
            AgentStatus::Refused,
            "That app runs as administrator or is protected; Orbit cannot control it.",
        );
    }

    let mut history: Vec<String> = vec![];
    let mut typed: HashSet<String> = HashSet::new(); // texts already typed in this run; typing one again is asked about
    let mut actions: Vec<AgentAction> = vec![];
    let mut approved = false;
    // How much the next request shows: 0 nothing (opening an app or a website needs no picture), 1 the front app's
    // controls as text, 2 a screenshot. Asking to look moves up one; after steps run, the next request starts at 1.
    let mut look = 0u8;
    // Requests that run nothing (asking to look, a click after another step) count too, so a run always ends.
    for _ in 0..MAX_STEPS * 2 {
        if actions.len() >= MAX_STEPS {
            break;
        }
        let t = Instant::now();
        let listed = if look == 1 {
            deps.status("Looking at the screen");
            let c = deps.controls().await;
            check!();
            c
        } else {
            None
        };
        let shot = if look == 2 || (look == 1 && listed.is_none()) {
            deps.status("Looking at the screen");
            let mut shot = deps.shoot().await;
            check!();
            if shot.is_none() {
                // A capture can fail for a moment while the screen changes: one more try before giving up.
                tokio::time::sleep(Duration::from_millis(150)).await;
                shot = deps.shoot().await;
                check!();
            }
            let Some(shot) = shot else {
                return result(AgentStatus::Failed, "Could not capture the screen.");
            };
            look = 2;
            Some(shot)
        } else {
            None
        };
        let look_ms = t.elapsed().as_millis();
        // The display the points of this answer are on.
        let bounds = match (&shot, &listed) {
            (Some((_, b)), _) | (None, Some((_, b))) => Some(*b),
            _ => None,
        };
        let view = match (&shot, &listed) {
            (Some((png, _)), _) => View::Picture(png),
            (None, Some((text, _))) => View::Controls(text),
            _ => View::Text,
        };
        let kind_seen = match view {
            View::Text => "text",
            View::Controls(_) => "controls",
            View::Picture(_) => "picture",
        };

        deps.status("Thinking");
        let t = Instant::now();
        let next = deps.next(view, &history).await;
        let model_ms = t.elapsed().as_millis();
        println!("agent request view={kind_seen} look_ms={look_ms} model_ms={model_ms}");
        let answer = match next {
            Ok(a) => a,
            Err(e) => {
                check!();
                return result(
                    AgentStatus::Failed,
                    if e.is_empty() {
                        "The model request failed."
                    } else {
                        &e
                    },
                );
            }
        };
        check!();
        let had_picture = bounds.is_some();
        if answer.steps.is_empty() {
            look = (look + 1).min(2); // it asked to see more
            continue;
        }
        look = 1; // after these steps, a fresh look first

        if !approved {
            let shown: Vec<Step> = answer
                .steps
                .iter()
                .filter(|s| !ends(&s.action))
                .cloned()
                .collect();
            if !shown.is_empty() {
                println!("agent asking");
                let t = Instant::now();
                let ok = deps.approve_plan(&shown).await;
                println!("agent ask_ms={}", t.elapsed().as_millis());
                check!();
                if !ok {
                    return result(AgentStatus::Stopped, "Plan not approved.");
                }
                approved = true;
            }
        }

        for (i, step) in answer.steps.iter().enumerate() {
            let a = step.action.clone();
            match &a {
                // "Done" before anything ran and without a picture is a guess: look first.
                AgentAction::Done { .. } if actions.is_empty() && !had_picture => break,
                AgentAction::Done { summary } => return result(AgentStatus::Done, summary),
                AgentAction::Fail { reason } => return result(AgentStatus::Failed, reason),
                // A point is only right on the picture it was read from: after any step, look again first.
                AgentAction::Click { .. } if i > 0 || !had_picture => break,
                _ => {}
            }
            let n = actions.len();
            actions.push(a.clone());
            if stuck(&actions, MAX_REPEATS) {
                return result(
                    AgentStatus::Stopped,
                    "The same step kept repeating, so Orbit stopped.",
                );
            }

            let t = Instant::now();
            let at = match (&a, bounds) {
                (AgentAction::Click { x, y, .. }, Some(b)) => Some(grid_to_screen(*x, *y, b)),
                _ => None,
            };
            let password = match (&a, at) {
                (AgentAction::Click { .. }, Some((x, y))) => deps.password_at(x, y).await,
                (AgentAction::Type { .. }, _) => deps.password_focused().await,
                _ => false,
            };
            check!();

            let fg = deps.foreground().await;
            check!();
            if let Err(reason) = guard(fg.as_ref(), password, &a) {
                return AgentResult {
                    status: AgentStatus::Refused,
                    message: format!("Step {} ({}): {reason}", n + 1, kind(&a)),
                };
            }
            let guard_ms = t.elapsed().as_millis();

            // The plan was approved once; steps then run on their own. Only a step the model calls irreversible asks again. Esc stops any time.
            if step.risky {
                println!("agent asking");
                let go = deps.confirm(&describe(step), true).await;
                check!();
                if !go {
                    return stopped();
                }
            }

            if let AgentAction::Type { text } = &a {
                if typed.contains(text) {
                    println!("agent asking");
                    let go = deps
                        .confirm("It is about to type the same text again. Go?", true)
                        .await;
                    check!();
                    if !go {
                        return stopped();
                    }
                }
                typed.insert(text.clone());
            }

            deps.status(&if step.say.is_empty() {
                describe(step)
            } else {
                step.say.clone()
            });
            let t = Instant::now();
            let why = deps.exec(&a, at).await;
            // Durations only, never the text or the picture.
            println!(
                "agent step={} kind={} guard_ms={guard_ms} exec_ms={}",
                n + 1,
                kind(&a),
                t.elapsed().as_millis()
            );
            check!();
            if !why.is_empty() {
                return AgentResult {
                    status: AgentStatus::Failed,
                    message: format!("Step {} ({}): {why}", n + 1, kind(&a)),
                };
            }

            // What was meant, so the model can tell the task is done and not repeat it.
            history.push(if step.say.is_empty() {
                history_line(&a)
            } else {
                format!("{} ({})", step.say, history_line(&a))
            });
            tokio::select! {
                _ = cancel.cancelled() => {}
                _ = deps.settle(settle) => {}
            }
            check!();
            if actions.len() >= MAX_STEPS {
                break;
            }
        }
    }
    result(
        AgentStatus::Failed,
        &format!("Gave up after {MAX_STEPS} steps."),
    )
}

fn ends(a: &AgentAction) -> bool {
    matches!(a, AgentAction::Done { .. } | AgentAction::Fail { .. })
}

fn kind(a: &AgentAction) -> &'static str {
    match a {
        AgentAction::Click { .. } => "click",
        AgentAction::Type { .. } => "type",
        AgentAction::Key { .. } => "key",
        AgentAction::Scroll { .. } => "scroll",
        AgentAction::OpenApp { .. } => "open app",
        AgentAction::OpenUrl { .. } => "open website",
        AgentAction::Done { .. } => "done",
        AgentAction::Fail { .. } => "fail",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct Mock {
        steps: VecDeque<Step>,
        fg: Option<Foreground>,
        password: bool,
        approve: bool,
        confirm: bool,
        exec_error: String,
        shoot_ok: bool,
        shoot_fails: usize,
        log: Vec<String>,
        confirms: Vec<String>,
        cancel: Option<(usize, CancellationToken)>,
        execs: usize,
        /// Whole answers, used before `steps`. Without them a request with no picture just asks to look.
        answers: VecDeque<Answer>,
        pictures: Vec<bool>,
        approved: Vec<usize>,
        controls: Option<String>,
    }

    fn mock(steps: Vec<Step>) -> Mock {
        Mock {
            steps: steps.into(),
            fg: Some(Foreground {
                process: "notepad".into(),
                unreadable: false,
            }),
            password: false,
            approve: true,
            confirm: true,
            exec_error: String::new(),
            shoot_ok: true,
            shoot_fails: 0,
            log: vec![],
            confirms: vec![],
            cancel: None,
            execs: 0,
            answers: VecDeque::new(),
            pictures: vec![],
            approved: vec![],
            controls: None,
        }
    }

    #[async_trait]
    impl AgentDeps for Mock {
        async fn shoot(&mut self) -> Option<(Vec<u8>, Rect)> {
            if self.shoot_fails > 0 {
                self.shoot_fails -= 1;
                return None;
            }
            self.shoot_ok.then(|| {
                (
                    vec![1],
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 1001.0,
                        height: 1001.0,
                    },
                )
            })
        }
        async fn next(&mut self, view: View<'_>, history: &[String]) -> Result<Answer, String> {
            self.log.push(format!("history={}", history.len()));
            let png = match view {
                View::Picture(p) => Some(p),
                View::Controls(_) => {
                    self.log.push("controls".into());
                    Some(&[][..])
                }
                View::Text => None,
            };
            self.pictures.push(png.is_some());
            if let Some(a) = self.answers.pop_front() {
                return Ok(a);
            }
            if png.is_none() {
                return Ok(Answer {
                    steps: vec![],
                    look: true,
                });
            }
            self.steps
                .pop_front()
                .map(|s| Answer {
                    steps: vec![s],
                    look: false,
                })
                .ok_or_else(|| "no more steps".to_string())
        }
        async fn foreground(&mut self) -> Option<Foreground> {
            self.fg.clone()
        }
        async fn controls(&mut self) -> Option<(String, Rect)> {
            self.controls.clone().map(|c| {
                (
                    c,
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 1001.0,
                        height: 1001.0,
                    },
                )
            })
        }
        async fn password_at(&mut self, _x: i32, _y: i32) -> bool {
            self.password
        }
        async fn password_focused(&mut self) -> bool {
            self.password
        }
        async fn approve_plan(&mut self, first: &[Step]) -> bool {
            self.approved.push(first.len());
            self.approve
        }
        async fn confirm(&mut self, text: &str, _risky: bool) -> bool {
            self.confirms.push(text.into());
            self.confirm
        }
        async fn exec(&mut self, a: &AgentAction, at: Option<(i32, i32)>) -> String {
            self.execs += 1;
            self.log.push(format!("exec {} at={at:?}", kind(a)));
            if let Some((n, c)) = &self.cancel {
                if self.execs >= *n {
                    c.cancel();
                }
            }
            self.exec_error.clone()
        }
        fn status(&mut self, _text: &str) {}
    }

    fn click(say: &str) -> Step {
        Step {
            action: AgentAction::Click {
                x: 500.0,
                y: 500.0,
                right: false,
                double: false,
            },
            say: say.into(),
            risky: false,
        }
    }

    fn typ(text: &str) -> Step {
        Step {
            action: AgentAction::Type { text: text.into() },
            say: "Typing".into(),
            risky: false,
        }
    }

    fn done() -> Step {
        Step {
            action: AgentAction::Done {
                summary: "All done.".into(),
            },
            say: "All done.".into(),
            risky: false,
        }
    }

    async fn run(m: &mut Mock) -> AgentResult {
        run_agent(m, &CancellationToken::new(), Duration::ZERO).await
    }

    #[tokio::test]
    async fn a_task_runs_and_finishes() {
        let mut m = mock(vec![click("Open"), typ("hello"), done()]);
        let r = run(&mut m).await;
        assert_eq!(r, result(AgentStatus::Done, "All done."));
        assert_eq!(m.execs, 2);
        assert!(m
            .log
            .contains(&"exec click at=Some((500, 500))".to_string()));
        assert!(
            m.log.contains(&"history=2".to_string()),
            "the model is told what was done"
        );
    }

    #[tokio::test]
    async fn an_unapproved_plan_runs_nothing() {
        let mut m = mock(vec![click("Open"), done()]);
        m.approve = false;
        assert_eq!(
            run(&mut m).await,
            result(AgentStatus::Stopped, "Plan not approved.")
        );
        assert_eq!(m.execs, 0);
    }

    #[tokio::test]
    async fn the_model_can_fail_the_task() {
        let mut m = mock(vec![Step {
            action: AgentAction::Fail {
                reason: "No luck".into(),
            },
            say: "No luck".into(),
            risky: false,
        }]);
        assert_eq!(run(&mut m).await, result(AgentStatus::Failed, "No luck"));
    }

    #[tokio::test]
    async fn protected_apps_and_unknown_foregrounds_are_refused_up_front() {
        let mut m = mock(vec![click("x")]);
        m.fg = Some(Foreground {
            process: "taskmgr".into(),
            unreadable: true,
        });
        assert_eq!(run(&mut m).await.status, AgentStatus::Refused);
        m.fg = None;
        assert_eq!(run(&mut m).await.status, AgentStatus::Refused);
        assert_eq!(m.execs, 0);
    }

    #[tokio::test]
    async fn password_fields_are_never_touched() {
        let mut m = mock(vec![click("Open the login")]);
        m.password = true;
        let r = run(&mut m).await;
        assert_eq!(r.status, AgentStatus::Refused);
        assert!(r
            .message
            .starts_with("Step 1 (click): That is a password field."));
        assert_eq!(m.execs, 0);
        let mut m = mock(vec![typ("secret")]);
        m.password = true;
        assert_eq!(run(&mut m).await.status, AgentStatus::Refused);
        assert_eq!(m.execs, 0);
    }

    #[tokio::test]
    async fn only_risky_steps_ask_again() {
        let mut risky = click("Send it");
        risky.risky = true;
        let mut m = mock(vec![click("Open"), risky, done()]);
        assert_eq!(run(&mut m).await.status, AgentStatus::Done);
        assert_eq!(m.confirms.len(), 1);
        assert!(m.confirms[0].starts_with("Cannot be undone. Send it"));
    }

    #[tokio::test]
    async fn refusing_a_risky_step_stops() {
        let mut risky = click("Delete");
        risky.risky = true;
        let mut m = mock(vec![risky]);
        m.confirm = false;
        assert_eq!(run(&mut m).await, result(AgentStatus::Stopped, "Stopped."));
        assert_eq!(m.execs, 0);
    }

    #[tokio::test]
    async fn typing_the_same_text_twice_is_asked_about() {
        let mut m = mock(vec![typ("hi"), click("Elsewhere"), typ("hi"), done()]);
        assert_eq!(run(&mut m).await.status, AgentStatus::Done);
        assert_eq!(
            m.confirms,
            vec!["It is about to type the same text again. Go?".to_string()]
        );
    }

    #[tokio::test]
    async fn a_stuck_loop_is_stopped() {
        let mut m = mock(vec![click("a"), click("a"), click("a"), click("a")]);
        let r = run(&mut m).await;
        assert_eq!(
            r,
            result(
                AgentStatus::Stopped,
                "The same step kept repeating, so Orbit stopped."
            )
        );
        assert_eq!(m.execs, 2);
    }

    #[tokio::test]
    async fn a_failing_step_ends_the_run_with_its_reason() {
        let mut m = mock(vec![click("Open"), done()]);
        m.exec_error = "The pointer is locked.".into();
        assert_eq!(
            run(&mut m).await,
            result(
                AgentStatus::Failed,
                "Step 1 (click): The pointer is locked."
            )
        );
    }

    #[tokio::test]
    async fn no_picture_and_model_errors_fail_cleanly() {
        let mut m = mock(vec![]);
        m.shoot_ok = false;
        assert_eq!(
            run(&mut m).await,
            result(AgentStatus::Failed, "Could not capture the screen.")
        );
        let mut m = mock(vec![]);
        assert_eq!(
            run(&mut m).await,
            result(AgentStatus::Failed, "no more steps")
        );
    }

    #[tokio::test]
    async fn the_step_cap_ends_a_wandering_run() {
        let mut steps = vec![];
        for i in 0..40 {
            steps.push(Step {
                action: AgentAction::Scroll {
                    amount: if i % 2 == 0 { 1 } else { -1 },
                },
                say: "Scroll".into(),
                risky: false,
            });
        }
        let mut m = mock(steps);
        assert_eq!(
            run(&mut m).await,
            result(AgentStatus::Failed, "Gave up after 25 steps.")
        );
        assert_eq!(m.execs, 25);
    }

    #[tokio::test]
    async fn escape_stops_at_the_next_check() {
        let cancel = CancellationToken::new();
        let mut m = mock(vec![click("a"), typ("b"), click("c"), done()]);
        m.cancel = Some((1, cancel.clone()));
        let r = run_agent(&mut m, &cancel, Duration::ZERO).await;
        assert_eq!(r, result(AgentStatus::Stopped, "Stopped."));
        assert_eq!(m.execs, 1);
        let pre = CancellationToken::new();
        pre.cancel();
        assert_eq!(
            run_agent(&mut mock(vec![done()]), &pre, Duration::ZERO)
                .await
                .status,
            AgentStatus::Stopped
        );
    }

    fn open(name: &str) -> Step {
        Step {
            action: AgentAction::OpenApp { name: name.into() },
            say: format!("Opening {name}"),
            risky: false,
        }
    }

    fn batch(steps: Vec<Step>) -> Answer {
        Answer { steps, look: false }
    }

    #[tokio::test]
    async fn opening_an_app_and_typing_needs_one_request_and_no_picture() {
        let mut m = mock(vec![]);
        m.answers = vec![batch(vec![open("Notepad"), typ("hello"), done()])].into();
        assert_eq!(run(&mut m).await, result(AgentStatus::Done, "All done."));
        assert_eq!(
            (m.execs, m.pictures.clone(), m.approved.clone()),
            (2, vec![false], vec![2])
        );
    }

    #[tokio::test]
    async fn a_click_after_another_step_waits_for_a_new_picture() {
        let mut m = mock(vec![click("Then"), done()]);
        m.answers = vec![batch(vec![open("Paint"), click("Stale")])].into();
        assert_eq!(run(&mut m).await.status, AgentStatus::Done);
        assert_eq!(m.pictures, vec![false, true, true]);
        assert_eq!(
            m.log.iter().filter(|l| l.starts_with("exec click")).count(),
            1
        );
        assert_eq!(m.execs, 2);
    }

    #[tokio::test]
    async fn done_without_a_picture_and_without_steps_looks_first() {
        let mut m = mock(vec![done()]);
        m.answers = vec![batch(vec![done()])].into();
        assert_eq!(run(&mut m).await.status, AgentStatus::Done);
        assert_eq!(m.pictures, vec![false, true]);
    }

    #[tokio::test]
    async fn every_step_of_a_batch_is_still_checked() {
        let mut m = mock(vec![]);
        m.answers = vec![batch(vec![open("Notepad"), typ("secret"), done()])].into();
        m.password = true;
        let r = run(&mut m).await;
        assert_eq!(r.status, AgentStatus::Refused);
        assert!(r.message.starts_with("Step 2 (type)"), "{}", r.message);
        assert_eq!(m.execs, 1);

        let mut send = typ("hi");
        send.risky = true;
        let mut m = mock(vec![]);
        m.answers = vec![batch(vec![open("Mail"), send, done()])].into();
        m.confirm = false;
        assert_eq!(run(&mut m).await.status, AgentStatus::Stopped);
        assert_eq!((m.execs, m.confirms.len()), (1, 1));
    }

    #[tokio::test]
    async fn the_control_list_comes_before_a_picture() {
        // Asks to look: gets the controls. Asks again: gets the picture. After a click, the controls again.
        let mut m = mock(vec![]);
        m.controls = Some("- button \"Save\" at 500,500".into());
        let look = Answer {
            steps: vec![],
            look: true,
        };
        m.answers = vec![
            look.clone(),
            look,
            batch(vec![click("Save")]),
            batch(vec![done()]),
        ]
        .into();
        assert_eq!(run(&mut m).await.status, AgentStatus::Done);
        assert_eq!(m.log.iter().filter(|l| *l == "controls").count(), 2);
        assert!(m
            .log
            .contains(&"exec click at=Some((500, 500))".to_string()));
    }

    #[tokio::test]
    async fn one_failed_capture_is_tried_again() {
        let mut m = mock(vec![click("Open"), done()]);
        m.shoot_fails = 1;
        assert_eq!(run(&mut m).await.status, AgentStatus::Done);
        let mut m = mock(vec![click("Open"), done()]);
        m.shoot_fails = 2;
        assert_eq!(
            run(&mut m).await,
            result(AgentStatus::Failed, "Could not capture the screen.")
        );
    }
}
