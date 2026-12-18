//! Pure parts of the experimental computer-use agent. Ported from `agent/core.ts`.
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::OnceLock;

pub const MAX_STEPS: usize = 25;
/// The same action this many times in a row means the model is stuck.
pub const MAX_REPEATS: usize = 3;
pub const MAX_TYPE_CHARS: usize = 500;
pub const MAX_PLAN_STEPS: usize = 12;
/// The model answers in a 0-1000 grid over the picture, whatever its pixel size.
pub const COORD_SCALE: f64 = 1000.0;
/// Most steps one answer may carry. Each still passes every check before it runs.
pub const MAX_BATCH: usize = 6;

#[derive(Debug, Clone, PartialEq)]
pub enum AgentAction {
    Click {
        x: f64,
        y: f64,
        right: bool,
        double: bool,
    },
    Type {
        text: String,
    },
    Key {
        combo: String,
    },
    Scroll {
        amount: i32,
    },
    /// Opens an app by its name, the way a person does from Start. Needs no picture.
    OpenApp {
        name: String,
    },
    /// Opens an https address in the default browser. Needs no picture.
    OpenUrl {
        url: String,
    },
    Done {
        summary: String,
    },
    Fail {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub action: AgentAction,
    /// One plain sentence shown before the step runs.
    pub say: String,
    /// The model thinks this cannot be undone (send, submit, delete, pay).
    pub risky: bool,
}

/// A spoken request becomes an agent task only when it opens with one of these words; everything else stays an ordinary voice question.
const TRIGGERS: [&str; 4] = ["computer", "agent", "orbit do", "take control"];

/// The task after the trigger word, or None when the transcript is no agent request.
pub fn agent_task(transcript: &str) -> Option<String> {
    let t = transcript.trim();
    let lower: String = t.to_lowercase();
    let lower = lower.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    for w in TRIGGERS {
        if !lower.starts_with(w) {
            continue;
        }
        let rest = &lower[w.len()..];
        if rest
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            continue; // "computers are..." is not the trigger
        }
        // Cut the same amount off the end of the original text, so the task keeps its own casing.
        let tail_chars = rest.chars().count();
        let skip = t.chars().count() - tail_chars;
        let task: String = t.chars().skip(skip).collect();
        let task = task
            .trim_start_matches(|c: char| c.is_whitespace() || ",.:;!-".contains(c))
            .trim()
            .to_string();
        return if task.is_empty() { None } else { Some(task) };
    }
    None
}

const KEY_NAMES: [&str; 14] = [
    "enter",
    "tab",
    "escape",
    "backspace",
    "delete",
    "space",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
];
const MODS: [&str; 4] = ["ctrl", "alt", "shift", "win"];

/// A key combo like "ctrl+t" or "enter", checked; None if it is not one the helper can press. Alt+F4 and every
/// Windows-key combo except "win" and "win+d" are refused.
pub fn normalize_combo(raw: &str) -> Option<String> {
    let whole = raw.to_lowercase();
    let whole = whole.trim();
    if whole == "win" || whole == "win+d" {
        return Some(whole.to_string()); // Start menu and show desktop: how a task reaches an app that is not on screen
    }
    let combo = parse_combo(raw)?;
    let (mods, key) = combo.rsplit_once('+').unwrap_or(("", &combo));
    if mods.split('+').any(|m| m == "win") || (mods.split('+').any(|m| m == "alt") && key == "f4") {
        return None; // closing windows and Windows-key shortcuts are never the agent's call
    }
    Some(combo)
}

/// A shortcut the user typed for a "Press keys" ring action (#106), such as "Ctrl+Shift+T" or "Win+D", in the
/// helper's form ("ctrl+shift+t"). Unlike the agent's combos, any Windows-key shortcut and Alt+F4 are the user's call.
pub fn user_combo(raw: &str) -> Option<String> {
    parse_combo(raw)
}

fn parse_combo(raw: &str) -> Option<String> {
    static FKEY: OnceLock<Regex> = OnceLock::new();
    let fkey = FKEY.get_or_init(|| Regex::new(r"^f([1-9]|1[0-2])$").unwrap());
    let alias = |p: &str| {
        match p {
            "control" => "ctrl",
            "windows" | "super" | "meta" => "win",
            "esc" => "escape",
            "del" => "delete",
            "return" => "enter",
            "pgup" => "pageup",
            "pgdn" => "pagedown",
            p => p,
        }
        .to_string()
    };
    let parts: Vec<String> = raw
        .to_lowercase()
        .split('+')
        .map(|p| alias(p.trim()))
        .collect();
    if parts.is_empty() || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    let key = parts.last()?.clone();
    let mods = &parts[..parts.len() - 1];
    let uniq: HashSet<&String> = mods.iter().collect();
    if uniq.len() != mods.len() || !mods.iter().all(|m| MODS.contains(&m.as_str())) {
        return None;
    }
    let single = key.chars().count() == 1
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if !(KEY_NAMES.contains(&key.as_str()) || single || fkey.is_match(&key) || key == "win") {
        return None;
    }
    if key == "win" && !mods.is_empty() {
        return None;
    }
    Some(parts.join("+"))
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}

/// One answer from the model: the steps to run in order, or a request to see the screen first.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub steps: Vec<Step>,
    pub look: bool,
}

fn json_object(raw: &str) -> Option<Value> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end < start {
        return None;
    }
    serde_json::from_str(&raw[start..=end]).ok()
}

/// The model's answer is untrusted text: one step, `{"steps": [...]}`, or `{"look": true}`. Every step is checked; one bad
/// step, too many steps, or "done"/"fail" before the end makes the whole answer unusable.
pub fn parse_answer(raw: &str) -> Option<Answer> {
    let o = json_object(raw)?;
    let obj = o.as_object()?;
    let Some(list) = obj.get("steps") else {
        if obj.get("look") == Some(&Value::Bool(true)) && obj.get("action").is_none() {
            return Some(Answer {
                steps: vec![],
                look: true,
            });
        }
        return Some(Answer {
            steps: vec![step_of(&o)?],
            look: false,
        });
    };
    let list = list
        .as_array()
        .filter(|l| (1..=MAX_BATCH).contains(&l.len()))?;
    let steps: Vec<Step> = list.iter().map(step_of).collect::<Option<_>>()?;
    let ends = |s: &Step| {
        matches!(
            s.action,
            AgentAction::Done { .. } | AgentAction::Fail { .. }
        )
    };
    if steps[..steps.len() - 1].iter().any(ends) {
        return None;
    }
    Some(Answer { steps, look: false })
}

/// The model's answer is untrusted text: pulls out one JSON object and checks every field. None when anything is off.
pub fn parse_step(raw: &str) -> Option<Step> {
    step_of(&json_object(raw)?)
}

fn step_of(o: &Value) -> Option<Step> {
    let obj = o.as_object()?;
    let say: String = obj
        .get("say")
        .and_then(Value::as_str)
        .map(|s| s.trim().chars().take(200).collect())
        .unwrap_or_default();
    let risky = obj.get("risky") == Some(&Value::Bool(true));
    let a = obj.get("action").and_then(Value::as_str).unwrap_or("");
    let action = match a {
        "click" | "double_click" | "right_click" => {
            let (x, y) = (num(obj.get("x")?)?, num(obj.get("y")?)?);
            ((0.0..=COORD_SCALE).contains(&x) && (0.0..=COORD_SCALE).contains(&y)).then_some(
                AgentAction::Click {
                    x,
                    y,
                    right: a == "right_click",
                    double: a == "double_click",
                },
            )
        }
        "type" => obj
            .get("text")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty() && t.encode_utf16().count() <= MAX_TYPE_CHARS)
            .map(|t| AgentAction::Type { text: t.into() }),
        "key" => obj
            .get("combo")
            .and_then(Value::as_str)
            .and_then(normalize_combo)
            .map(|combo| AgentAction::Key { combo }),
        "scroll" => num(obj.get("amount")?)
            .filter(|n| *n != 0.0 && n.abs() <= 20.0)
            .map(|n| AgentAction::Scroll {
                amount: n.round() as i32,
            }),
        "open_app" => obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|n| (1..=60).contains(&n.chars().count()) && !n.chars().any(|c| c.is_control()))
            .map(|n| AgentAction::OpenApp { name: n.into() }),
        "open_url" => obj
            .get("url")
            .and_then(Value::as_str)
            .and_then(crate::settings::website)
            .map(|url| AgentAction::OpenUrl { url }),
        "done" => Some(AgentAction::Done {
            summary: if say.is_empty() {
                "Done.".into()
            } else {
                say.clone()
            },
        }),
        "fail" => Some(AgentAction::Fail {
            reason: if say.is_empty() {
                "The task could not be completed.".into()
            } else {
                say.clone()
            },
        }),
        _ => None,
    }?;
    if say.is_empty() && !matches!(action, AgentAction::Done { .. } | AgentAction::Fail { .. }) {
        return None; // every step shown for approval needs a sentence
    }
    Some(Step { action, say, risky })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A point on the 0-1000 grid to physical screen pixels of the captured display. `bounds` is that display in physical pixels.
pub fn grid_to_screen(x: f64, y: f64, bounds: Rect) -> (i32, i32) {
    let round = |v: f64| (v + 0.5).floor();
    (
        (bounds.x + round(x / COORD_SCALE * (bounds.width - 1.0))) as i32,
        (bounds.y + round(y / COORD_SCALE * (bounds.height - 1.0))) as i32,
    )
}

/// Most controls listed for the model; the nearest to the top of the window tree come first.
pub const MAX_CONTROLS: usize = 150;
/// Fewer named controls than this and the list says too little: the model gets a picture instead.
const MIN_CONTROLS: usize = 3;

/// One control of the app in front: what it is, its name, its rectangle in physical pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct UiControl {
    pub kind: String,
    pub name: String,
    pub rect: Rect,
}

/// The controls as lines for the model, each with the grid point of its middle on `screen` (the same grid as a
/// screenshot, so a click works the same way). Controls off that screen are left out. None when too few are named.
pub fn controls_text(controls: &[UiControl], screen: Rect) -> Option<String> {
    let grid = |v: f64, start: f64, size: f64| ((v - start) / (size - 1.0) * COORD_SCALE).round();
    let lines: Vec<String> = controls
        .iter()
        .filter_map(|c| {
            let (cx, cy) = (
                c.rect.x + c.rect.width / 2.0,
                c.rect.y + c.rect.height / 2.0,
            );
            let (gx, gy) = (
                grid(cx, screen.x, screen.width),
                grid(cy, screen.y, screen.height),
            );
            if !(0.0..=COORD_SCALE).contains(&gx) || !(0.0..=COORD_SCALE).contains(&gy) {
                return None;
            }
            let name: String = c
                .name
                .chars()
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .take(60)
                .collect::<String>()
                .trim()
                .replace('"', "'");
            Some(format!("- {} \"{name}\" at {gx},{gy}", c.kind))
        })
        .take(MAX_CONTROLS)
        .collect();
    let named = lines.iter().filter(|l| !l.contains(" \"\" at ")).count();
    (named >= MIN_CONTROLS).then(|| lines.join("\n"))
}

/// Size to shrink a capture to before sending: longest side capped, aspect ratio kept. The model never sees more than this.
pub fn shot_size(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let k = (max_side as f64 / width.max(height) as f64).min(1.0);
    (
        ((width as f64 * k).round() as u32).max(1),
        ((height as f64 * k).round() as u32).max(1),
    )
}

/// Compact text for the confirm chip.
pub fn describe(s: &Step) -> String {
    let cut = |t: &str| {
        if t.chars().count() > 60 {
            format!("{}…", t.chars().take(60).collect::<String>())
        } else {
            t.to_string()
        }
    };
    let what = match &s.action {
        AgentAction::Click { right, double, .. } => (if *double {
            "Double-click here"
        } else if *right {
            "Right-click here"
        } else {
            "Click here"
        })
        .to_string(),
        AgentAction::Type { text } => format!("Type \"{}\"", cut(text)),
        AgentAction::Key { combo } => format!("Press {combo}"),
        AgentAction::Scroll { amount } => {
            format!("Scroll {}", if *amount > 0 { "down" } else { "up" })
        }
        AgentAction::OpenApp { name } => format!("Open {}", cut(name)),
        AgentAction::OpenUrl { url } => format!("Open {}", cut(url)),
        AgentAction::Done { summary } => summary.clone(),
        AgentAction::Fail { reason } => reason.clone(),
    };
    format!(
        "{}{}{}",
        if s.risky { "Cannot be undone. " } else { "" },
        if s.say.is_empty() {
            String::new()
        } else {
            format!("{} — ", s.say)
        },
        what
    )
}

/// Whether the last `n` actions are identical, i.e. the loop is going nowhere.
pub fn stuck(history: &[AgentAction], n: usize) -> bool {
    history.len() >= n
        && history[history.len() - n..]
            .iter()
            .all(|a| *a == history[history.len() - 1])
}

/// Which app is in front. `unreadable`: Orbit may not look into it (elevated or protected).
#[derive(Debug, Clone, PartialEq)]
pub struct Foreground {
    pub process: String,
    pub unreadable: bool,
}

/// Decides whether a step may touch the screen now. `password` means the click target or focused field is a password box.
pub fn guard(fg: Option<&Foreground>, password: bool, action: &AgentAction) -> Result<(), String> {
    let Some(fg) = fg else {
        return Err("Could not tell which app is in front.".into());
    };
    if fg.unreadable {
        return Err(
            "That app runs as administrator or is protected; Orbit cannot control it.".into(),
        );
    }
    if password && matches!(action, AgentAction::Click { .. } | AgentAction::Type { .. }) {
        return Err("That is a password field. Orbit never touches those.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_open_a_task() {
        assert_eq!(
            agent_task("computer, open Notepad").as_deref(),
            Some("open Notepad")
        );
        assert_eq!(
            agent_task("Computer open Notepad and type Hello").as_deref(),
            Some("open Notepad and type Hello")
        );
        assert_eq!(
            agent_task("  Agent: do the thing").as_deref(),
            Some("do the thing")
        );
        assert_eq!(agent_task("orbit do my task").as_deref(), Some("my task"));
        assert_eq!(
            agent_task("take control - close the tab").as_deref(),
            Some("close the tab")
        );
    }

    #[test]
    fn other_speech_is_not_a_task() {
        assert_eq!(agent_task("computers are great"), None);
        assert_eq!(agent_task("what is an agent"), None);
        assert_eq!(agent_task("computer"), None);
        assert_eq!(agent_task("computer, "), None);
        assert_eq!(agent_task(""), None);
    }

    #[test]
    fn combos_are_checked() {
        assert_eq!(normalize_combo("Ctrl+T").as_deref(), Some("ctrl+t"));
        assert_eq!(normalize_combo("enter").as_deref(), Some("enter"));
        assert_eq!(normalize_combo("win").as_deref(), Some("win"));
        assert_eq!(normalize_combo("WIN+D").as_deref(), Some("win+d"));
        assert_eq!(
            normalize_combo("ctrl+shift+f5").as_deref(),
            Some("ctrl+shift+f5")
        );
        for bad in [
            "alt+f4",
            "win+r",
            "ctrl+win+x",
            "ctrl+ctrl+a",
            "ctrl+",
            "",
            "ctrl+f13",
            "ctrl+ab",
            "super+a",
        ] {
            assert_eq!(normalize_combo(bad), None, "{bad}");
        }
    }

    #[test]
    fn user_combo_allows_windows_key_shortcuts_the_agent_may_not_press() {
        for (raw, want) in [
            ("Ctrl+Shift+T", "ctrl+shift+t"),
            ("Win+D", "win+d"),
            ("win + tab", "win+tab"),
            ("Windows+Shift+S", "win+shift+s"),
            ("Alt+F4", "alt+f4"),
            ("Ctrl+Esc", "ctrl+escape"),
            ("F5", "f5"),
            ("Win", "win"),
        ] {
            assert_eq!(user_combo(raw).as_deref(), Some(want), "{raw}");
        }
        for bad in [
            "",
            "ctrl+",
            "ctrl+ctrl+t",
            "hyper+t",
            "ctrl+f13",
            "ctrl+win",
            "ctrl+é",
            "ctrl+tt",
        ] {
            assert_eq!(user_combo(bad), None, "{bad}");
        }
        assert_eq!(normalize_combo("win+shift+s"), None);
        assert_eq!(normalize_combo("alt+f4"), None);
    }

    #[test]
    fn steps_are_parsed_and_checked() {
        let s =
            parse_step(r#"Here you go: {"action":"click","x":500,"y":250,"say":"Open the menu"}"#)
                .unwrap();
        assert_eq!(
            s.action,
            AgentAction::Click {
                x: 500.0,
                y: 250.0,
                right: false,
                double: false
            }
        );
        assert_eq!(s.say, "Open the menu");
        assert!(!s.risky);
        let r =
            parse_step(r#"{"action":"right_click","x":1,"y":2,"say":"x","risky":true}"#).unwrap();
        assert!(r.risky);
        assert!(matches!(r.action, AgentAction::Click { right: true, .. }));
        assert_eq!(
            parse_step(r#"{"action":"type","text":"hello","say":"Typing"}"#)
                .unwrap()
                .action,
            AgentAction::Type {
                text: "hello".into()
            }
        );
        assert_eq!(
            parse_step(r#"{"action":"scroll","amount":-3,"say":"Up"}"#)
                .unwrap()
                .action,
            AgentAction::Scroll { amount: -3 }
        );
        assert_eq!(
            parse_step(r#"{"action":"done"}"#).unwrap().action,
            AgentAction::Done {
                summary: "Done.".into()
            }
        );
        assert_eq!(
            parse_step(r#"{"action":"fail","say":"No luck"}"#)
                .unwrap()
                .action,
            AgentAction::Fail {
                reason: "No luck".into()
            }
        );
    }

    #[test]
    fn bad_steps_are_refused() {
        for bad in [
            "no json here",
            r#"{"action":"click","x":2000,"y":5,"say":"a"}"#,
            r#"{"action":"click","x":"5","y":5,"say":"a"}"#,
            r#"{"action":"click","x":5,"y":5}"#, // no sentence
            r#"{"action":"type","text":"","say":"a"}"#,
            r#"{"action":"key","combo":"alt+f4","say":"a"}"#,
            r#"{"action":"scroll","amount":0,"say":"a"}"#,
            r#"{"action":"scroll","amount":99,"say":"a"}"#,
            r#"{"action":"fly","say":"a"}"#,
            "{broken json}",
        ] {
            assert!(parse_step(bad).is_none(), "{bad}");
        }
        let long = format!(
            r#"{{"action":"type","text":"{}","say":"a"}}"#,
            "a".repeat(501)
        );
        assert!(parse_step(&long).is_none());
    }

    #[test]
    fn grid_maps_to_the_display() {
        let b = Rect {
            x: 100.0,
            y: 50.0,
            width: 1001.0,
            height: 501.0,
        };
        assert_eq!(grid_to_screen(0.0, 0.0, b), (100, 50));
        assert_eq!(grid_to_screen(1000.0, 1000.0, b), (1100, 550));
        assert_eq!(grid_to_screen(500.0, 500.0, b), (600, 300));
    }

    #[test]
    fn captures_shrink_to_the_longest_side() {
        assert_eq!(shot_size(2560, 1440, 1280), (1280, 720));
        assert_eq!(shot_size(800, 600, 1280), (800, 600));
        assert_eq!(shot_size(1, 5000, 1280), (1, 1280));
    }

    #[test]
    fn descriptions_say_what_will_happen() {
        let s = Step {
            action: AgentAction::Type { text: "hi".into() },
            say: "Typing a greeting".into(),
            risky: true,
        };
        assert_eq!(
            describe(&s),
            "Cannot be undone. Typing a greeting — Type \"hi\""
        );
        let k = Step {
            action: AgentAction::Key {
                combo: "ctrl+t".into(),
            },
            say: String::new(),
            risky: false,
        };
        assert_eq!(describe(&k), "Press ctrl+t");
    }

    #[test]
    fn repeats_are_detected() {
        let a = AgentAction::Key {
            combo: "tab".into(),
        };
        let b = AgentAction::Key {
            combo: "enter".into(),
        };
        assert!(!stuck(&[a.clone(), a.clone()], 3));
        assert!(stuck(&[b.clone(), a.clone(), a.clone(), a.clone()], 3));
        assert!(!stuck(&[a.clone(), a.clone(), b, a], 3));
    }

    #[test]
    fn the_guard_refuses_password_fields_and_protected_apps() {
        let ok = Foreground {
            process: "notepad".into(),
            unreadable: false,
        };
        let click = AgentAction::Click {
            x: 1.0,
            y: 1.0,
            right: false,
            double: false,
        };
        assert!(guard(Some(&ok), false, &click).is_ok());
        assert!(guard(None, false, &click).is_err());
        assert!(guard(
            Some(&Foreground {
                process: "x".into(),
                unreadable: true
            }),
            false,
            &click
        )
        .is_err());
        assert!(guard(Some(&ok), true, &click).is_err());
        assert!(guard(Some(&ok), true, &AgentAction::Type { text: "x".into() }).is_err());
        assert!(guard(
            Some(&ok),
            true,
            &AgentAction::Key {
                combo: "enter".into()
            }
        )
        .is_ok());
    }

    #[test]
    fn answers_hold_one_step_several_or_a_request_to_look() {
        let one = parse_answer(r#"{"action":"key","combo":"win","say":"Open Start"}"#).unwrap();
        assert_eq!((one.steps.len(), one.look), (1, false));
        assert_eq!(
            parse_answer(r#"{"look": true}"#).unwrap(),
            Answer {
                steps: vec![],
                look: true
            }
        );
        let many = parse_answer(
            r#"{"steps":[{"action":"open_app","name":" Notepad ","say":"Open Notepad"},{"action":"type","text":"hi","say":"Type"},{"action":"done","say":"Typed."}]}"#,
        )
        .unwrap();
        assert_eq!(
            many.steps[0].action,
            AgentAction::OpenApp {
                name: "Notepad".into()
            }
        );
        assert_eq!(many.steps.len(), 3);
        let url =
            parse_answer(r#"{"action":"open_url","url":"example.com","say":"Open it"}"#).unwrap();
        assert_eq!(
            url.steps[0].action,
            AgentAction::OpenUrl {
                url: "https://example.com".into()
            }
        );
    }

    #[test]
    fn a_bad_answer_is_refused_whole() {
        for bad in [
            r#"{"steps":[]}"#,
            r#"{"steps":[{"action":"done","say":"x"},{"action":"key","combo":"enter","say":"x"}]}"#,
            r#"{"steps":[{"action":"key","combo":"enter","say":"x"},{"action":"teleport","say":"x"}]}"#,
            r#"{"action":"open_url","url":"http://example.com","say":"x"}"#,
            r#"{"action":"open_url","url":"file:///C:/x.exe","say":"x"}"#,
            r#"{"action":"open_app","name":"","say":"x"}"#,
            r#"{"action":"open_app","name":"Notepad"}"#,
        ] {
            assert_eq!(parse_answer(bad), None, "{bad}");
        }
        let seven = format!(
            r#"{{"steps":[{}]}}"#,
            [r#"{"action":"key","combo":"tab","say":"x"}"#; MAX_BATCH + 1].join(",")
        );
        assert_eq!(parse_answer(&seven), None);
    }

    #[test]
    fn controls_become_lines_on_the_screenshot_grid() {
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1001.0,
            height: 1001.0,
        };
        let c = |kind: &str, name: &str, x: f64| UiControl {
            kind: kind.into(),
            name: name.into(),
            rect: Rect {
                x,
                y: 100.0,
                width: 20.0,
                height: 10.0,
            },
        };
        let list = [
            c("button", "Save", 0.0),
            c("text box", "Na\"me\n", 100.0),
            c("link", "", 200.0),
            c("button", "Off screen", 5000.0),
            c("tab", "Home", 300.0),
        ];
        let text = controls_text(&list, screen).unwrap();
        assert_eq!(
            text,
            "- button \"Save\" at 10,105\n- text box \"Na'me\" at 110,105\n- link \"\" at 210,105\n- tab \"Home\" at 310,105"
        );
        // The same point clicks the middle of the control.
        assert_eq!(grid_to_screen(10.0, 105.0, screen), (10, 105));
        assert_eq!(
            controls_text(&list[..2], screen),
            None,
            "too few named controls"
        );
    }
}
