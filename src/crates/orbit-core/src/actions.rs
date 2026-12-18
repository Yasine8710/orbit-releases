use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub label: String,
    /// For a custom action, the SVG of its icon (`icons`); the menus draw built-ins by id.
    pub icon: Option<&'static str>,
}

pub const BUILTIN: [(&str, &str); 8] = [
    ("translate", "Translate"),
    ("explain", "Explain"),
    ("examples", "Examples"),
    ("synonyms", "Synonyms"),
    ("rewrite", "Rewrite"),
    ("summarize", "Summarize"),
    ("fix", "Fix"),
    ("simplify", "Simplify"),
];

/// The ring holds at most this many discs: the 8 built-ins plus the user's own.
pub const MAX_RING_ACTIONS: usize = 12;
pub const MAX_CUSTOM_ACTIONS: usize = MAX_RING_ACTIONS - BUILTIN.len();

/// Entries that work on the screen, not on a selection.
pub const TOOLS: [(&str, &str); 2] = [("screenshot", "Screenshot"), ("ocr", "Screen text")];

pub fn is_tool(id: &str) -> bool {
    TOOLS.iter().any(|(t, _)| *t == id)
}

pub fn is_builtin(id: &str) -> bool {
    BUILTIN.iter().any(|(b, _)| *b == id)
}

/// What a custom action does when picked. Websites, programs and shortcuts are only ever what the user typed in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    /// Sends the selection to the AI with `prompt` as the task.
    #[default]
    Prompt,
    /// Opens `prompt`, an https address, in the default browser.
    Website,
    /// Starts `prompt`, the full path of a program, with no arguments and no shell.
    App,
    /// Presses `prompt`, a shortcut such as "ctrl+shift+t" (`agent::user_combo` form), in the app in front.
    Keys,
}

impl ActionKind {
    pub fn is_prompt(&self) -> bool {
        *self == ActionKind::Prompt
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CustomAction {
    pub id: String,
    pub label: String,
    /// The AI task, or for a website or program its address or path.
    pub prompt: String,
    #[serde(default, skip_serializing_if = "ActionKind::is_prompt")]
    pub kind: ActionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// An id from `icons::ACTION_ICONS`; none means the icon of its type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// What the user changed about a built-in action. Only differences from the default are stored.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BuiltinOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

pub type BuiltinOverrides = BTreeMap<String, BuiltinOverride>;

/// The task each built-in action sends. `{language}` is replaced by the target language.
pub fn default_prompt(id: &str) -> Option<&'static str> {
    Some(match id {
        "translate" => "Translate the text into {language}. If it is already in {language}, translate it into English.",
        "explain" => "Explain the meaning of the text simply, in {language}. If it is a single word or phrase, give its meaning in context.",
        "examples" => "Give 3 natural example sentences using the word or phrase in the text. Add a {language} translation to each.",
        "synonyms" => "List up to 6 synonyms (and 2 antonyms if they exist) for the word or phrase in the text, with a few words of nuance each.",
        "rewrite" => "Rewrite the text to be clearer and more professional. Keep the meaning and the language of the original.",
        "fix" => "Correct the spelling, grammar and punctuation of the text. Change nothing else and keep the language of the original.",
        "simplify" => "Rewrite the text in plain, simple words and short sentences. Keep the meaning and the language of the original.",
        "summarize" => "Summarize the text in {language} in at most 3 short bullet points.",
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RewriteTone {
    #[default]
    Default,
    Formal,
    Casual,
    Short,
}

fn tone_prompt(t: RewriteTone) -> Option<&'static str> {
    match t {
        RewriteTone::Default => None,
        RewriteTone::Formal => Some("Rewrite the text in a formal, polite, professional tone. Keep the meaning and the language of the original."),
        RewriteTone::Casual => Some("Rewrite the text in a relaxed, casual, friendly tone. Keep the meaning and the language of the original."),
        RewriteTone::Short => Some("Rewrite the text as briefly as possible. Keep the meaning and the language of the original."),
    }
}

/// Rewrite follows the chosen tone, unless the user edited the Rewrite prompt themselves: that wins.
pub fn with_rewrite_tone(overrides: &BuiltinOverrides, tone: RewriteTone) -> BuiltinOverrides {
    let mut out = overrides.clone();
    if let Some(p) = tone_prompt(tone) {
        if overrides
            .get("rewrite")
            .and_then(|o| o.prompt.as_ref())
            .is_none()
        {
            out.entry("rewrite".into()).or_default().prompt = Some(p.into());
        }
    }
    out
}

/// Visible built-ins (with the user's names), then custom actions.
pub fn ring_actions(custom: &[CustomAction], overrides: &BuiltinOverrides) -> Vec<Action> {
    let mut v: Vec<Action> = BUILTIN
        .iter()
        .filter(|(id, _)| overrides.get(*id).and_then(|o| o.hidden) != Some(true))
        .map(|(id, label)| Action {
            icon: None,
            id: (*id).into(),
            label: overrides
                .get(*id)
                .and_then(|o| o.label.clone())
                .unwrap_or_else(|| (*label).into()),
        })
        .collect();
    v.extend(custom.iter().take(MAX_CUSTOM_ACTIONS).map(|c| {
        Action {
            id: c.id.clone(),
            label: c.label.clone(),
            icon: crate::icons::svg(
                c.icon
                    .as_deref()
                    .unwrap_or(crate::icons::default_icon(c.kind)),
            ),
        }
    }));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_has_builtins_then_custom() {
        let c = vec![CustomAction {
            id: "poem".into(),
            label: "Poem".into(),
            prompt: "x".into(),
            ..Default::default()
        }];
        let r = ring_actions(&c, &BuiltinOverrides::new());
        assert_eq!(r.len(), 9);
        assert_eq!(r[0].id, "translate");
        assert_eq!(r[8].id, "poem");
    }

    #[test]
    fn hidden_builtin_leaves_the_ring_and_rename_shows() {
        let mut o = BuiltinOverrides::new();
        o.insert(
            "fix".into(),
            BuiltinOverride {
                hidden: Some(true),
                ..Default::default()
            },
        );
        o.insert(
            "explain".into(),
            BuiltinOverride {
                label: Some("Explique".into()),
                ..Default::default()
            },
        );
        let r = ring_actions(&[], &o);
        assert!(r.iter().all(|a| a.id != "fix"));
        assert_eq!(r[1].label, "Explique");
    }

    #[test]
    fn custom_actions_are_capped() {
        let c: Vec<_> = (0..9)
            .map(|i| CustomAction {
                id: format!("a{i}"),
                label: "A".into(),
                prompt: "p".into(),
                ..Default::default()
            })
            .collect();
        assert_eq!(ring_actions(&c, &BuiltinOverrides::new()).len(), 12);
    }

    #[test]
    fn tone_swaps_rewrite_unless_user_edited() {
        let o = with_rewrite_tone(&BuiltinOverrides::new(), RewriteTone::Formal);
        assert!(o["rewrite"].prompt.as_ref().unwrap().contains("formal"));
        let mut mine = BuiltinOverrides::new();
        mine.insert(
            "rewrite".into(),
            BuiltinOverride {
                prompt: Some("mine".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            with_rewrite_tone(&mine, RewriteTone::Short)["rewrite"]
                .prompt
                .as_deref(),
            Some("mine")
        );
        assert!(with_rewrite_tone(&BuiltinOverrides::new(), RewriteTone::Default).is_empty());
    }

    #[test]
    fn every_builtin_has_a_prompt() {
        for (id, _) in BUILTIN {
            assert!(default_prompt(id).is_some());
        }
    }
}
