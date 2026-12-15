//! The scripted first-run tour. Shortcuts come from the user's saved settings so the text is always true.
//! Ported from `tutorial-steps.ts`; the English wording is the translation key.
use crate::actions::BUILTIN;
use crate::i18n::{tr, UiLang};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scene {
    Select,
    Ring,
    Action,
    Keys,
    Stack,
    Pointer,
    Speak,
    Popup,
    Chat,
    Tray,
    Settings,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TutorialStep {
    pub scene: Scene,
    pub title: String,
    pub body: String,
    #[serde(rename = "actionId", skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
}

fn action_help(id: &str) -> &'static str {
    match id {
        "translate" => "Translates the text into the language you chose in Settings.",
        "explain" => "Says what the text means in plain words.",
        "examples" => "Shows the word or phrase used in example sentences.",
        "synonyms" => "Lists words with a similar meaning.",
        "rewrite" => "Rewrites the text so it reads better.",
        "summarize" => "Cuts a long text down to the key points.",
        "fix" => "Corrects spelling and grammar and keeps your meaning.",
        "simplify" => "Says the same thing in simpler words.",
        _ => "",
    }
}

/// The shortcuts the tour names.
pub struct TourKeys<'a> {
    pub ring: &'a str,
    pub speak: &'a str,
    pub translate: &'a str,
    pub voice: &'a str,
    pub agent: &'a str,
    pub chat: &'a str,
}

pub fn build_steps(k: &TourKeys, lang: UiLang) -> Vec<TutorialStep> {
    let t = |s: &str| tr(lang, s, &[]);
    let tv = |s: &str, key: &str| tr(lang, s, &[("key", key)]);
    let step = |scene: Scene, title: String, body: String| TutorialStep {
        scene,
        title,
        body,
        action_id: None,
    };
    let mut v = vec![
        step(Scene::Select, t("Select text anywhere"), t("In any app, a browser, a PDF or a chat, highlight the words you want help with.")),
        step(Scene::Ring, t("Open the ring"), tv("Press {key}. The ring appears right under your pointer and follows it.", k.ring)),
        step(
            Scene::Ring,
            t("Ring or Stack"),
            t("The action menu has two looks: a Ring around your pointer, or a Stack, a vertical list beside it. Choose one in Settings under Action menu. You can also rename, edit or delete any action in Settings under Actions."),
        ),
    ];
    v.extend(BUILTIN.iter().map(|(id, label)| TutorialStep {
        scene: Scene::Action,
        action_id: Some((*id).into()),
        title: t(label),
        body: t(action_help(id)),
    }));
    v.extend([
        step(Scene::Keys, t("Choose with the keyboard"), t("Arrow keys move, Enter runs, 1 to 9 jump straight to an action, Esc closes the ring.")),
        step(Scene::Stack, t("Here is the Stack"), t("With Stack selected, the actions appear as a vertical list beside your pointer instead of a ring. The keys are the same.")),
        step(
            Scene::Ring,
            t("Screenshot and Screen text"),
            t("The last two entries of the menu work on your screen, not on a selection. Screenshot: drag a region and Orbit copies it as an image. Screen text: drag a region and Orbit reads its text, then offers the usual actions."),
        ),
        step(Scene::Pointer, t("Find your pointer"), t("When you press a shortcut, four corner brackets flash around your pointer. Turn this off in Settings with Highlight pointer.")),
        step(Scene::Popup, t("Read the answer"), t("The answer streams in next to your pointer. Press Ctrl+Alt+C to copy it, Ctrl+Alt+V to replace your selection, or Esc to close it.")),
        step(
            Scene::Popup,
            t("Ask a follow-up"),
            t("Press Ctrl+Alt+F under an answer to type a question about it, such as \"shorter\" or \"explain it simpler\", then press Enter. The new answer replaces the old one. Esc closes just the input."),
        ),
        step(
            Scene::Popup,
            t("The box follows your pointer"),
            t("While Popup follows pointer is on, the answer box moves with your pointer, so use its shortcuts instead of clicking: Ctrl+Alt+C copies and closes, Ctrl+Alt+F asks a follow-up. Turn the option off in Settings to keep the box where it appeared. A long answer stops following by itself so you can scroll it."),
        ),
        step(Scene::Popup, t("Long answers"), t("The answer box has a fixed size. If the text is longer, press Show full answer to open all of it, and Show less to fold it back.")),
        step(
            Scene::Chat,
            t("Chat with Orbit"),
            tv("Press {key} to open a chat window in the middle of your screen. It uses the provider and model from Settings, and the reply appears as it is written. Esc hides it; New chat starts over. Nothing is saved to disk.", k.chat),
        ),
        step(Scene::Speak, t("Read aloud"), tv("Select text and press {key}. Orbit reads it out loud and the voice chip stays with your pointer. Press Esc to stop.", k.speak)),
        step(Scene::Speak, t("Translate and read aloud"), tv("Select text and press {key}. Orbit translates it into your target language, then reads the translation out loud.", k.translate)),
        step(
            Scene::Speak,
            t("Talk to Orbit"),
            tv("Optional. Turn on Voice commands in Settings, then hold {key}, say what you need and let go. The microphone is on only while you hold the keys. The audio goes to Google Gemini and is never saved.", k.voice),
        ),
        step(
            Scene::Speak,
            t("Speak about your selection"),
            tv("Select text first, then hold {key} and say \"make this shorter\" or \"translate it\". Orbit works on your selection, and Ctrl+Alt+V pastes the answer over it. Turn on Read voice answers aloud in Settings to hear the answer too.", k.voice),
        ),
        step(
            Scene::Speak,
            t("Computer control (experimental)"),
            tv("Optional and off by default. Turn it on in Settings, then hold {key} and say a task, such as \"open Notepad\". Orbit shows a plan, you approve it once, then it uses your real mouse and keyboard. Every step sends a screenshot to Google Gemini. Esc stops it.", k.agent),
        ),
        step(
            Scene::Tray,
            t("Orbit lives in the tray"),
            t("Orbit runs quietly in the background. Double-click its icon in the tray to open Settings, or right-click it for the menu: Open chat, Show tutorial, Quit Orbit and more. It checks for updates by itself and asks before restarting."),
        ),
        step(
            Scene::Settings,
            t("One last thing: your API key"),
            t("Open Settings, AI provider, and paste a key from Google Gemini, Anthropic or OpenAI. Or choose Ollama to run a model on your PC, with no key."),
        ),
    ]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> TourKeys<'static> {
        TourKeys {
            ring: "Control+Alt+Space",
            speak: "Control+Alt+R",
            translate: "Control+Alt+T",
            voice: "Control+Alt+M",
            agent: "Control+Alt+A",
            chat: "Alt+Q",
        }
    }

    #[test]
    fn the_tour_has_27_steps() {
        assert_eq!(build_steps(&keys(), UiLang::En).len(), 27);
    }

    #[test]
    fn the_shortcuts_come_from_the_settings() {
        let s = build_steps(&keys(), UiLang::En);
        assert_eq!(
            s[1].body,
            "Press Control+Alt+Space. The ring appears right under your pointer and follows it."
        );
        assert!(s
            .iter()
            .any(|x| x.scene == Scene::Chat && x.body.contains("Press Alt+Q ")));
        let mut k = keys();
        k.ring = "Control+Alt+Shift+Space";
        assert!(build_steps(&k, UiLang::En)[1]
            .body
            .contains("Control+Alt+Shift+Space"));
    }

    #[test]
    fn eight_action_steps_come_in_ring_order() {
        let s = build_steps(&keys(), UiLang::En);
        let ids: Vec<_> = s.iter().filter_map(|x| x.action_id.as_deref()).collect();
        assert_eq!(
            ids,
            [
                "translate",
                "explain",
                "examples",
                "synonyms",
                "rewrite",
                "summarize",
                "fix",
                "simplify"
            ]
        );
        assert_eq!(s[3].title, "Translate");
    }

    #[test]
    fn other_languages_translate_the_tour_and_keep_the_keys() {
        let fr = build_steps(&keys(), UiLang::Fr);
        assert_ne!(fr[0].title, "Select text anywhere");
        assert!(fr[1].body.contains("Control+Alt+Space"));
        let fa = build_steps(&keys(), UiLang::Fa);
        assert_ne!(fa[0].title, "Select text anywhere");
        assert!(fa[1].body.contains("Control+Alt+Space"));
    }
}
