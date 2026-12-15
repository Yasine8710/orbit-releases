//! The privacy notice shown once, on first launch. Ported from `first-run.ts`.
use crate::i18n::{tr, UiLang};

/// Title, message and detail of the dialog.
pub fn notice(lang: UiLang) -> (String, String, String) {
    let t = |s: &str| tr(lang, s, &[]);
    let body = [
        t("Orbit only acts when you press the shortcut and choose an action.") + "\n\n",
        t("- The selected text is sent to the AI provider you choose in Settings (Anthropic, Google Gemini or OpenAI; with Ollama it stays on this PC). Their own terms and privacy policy apply.") + "\n",
        t("- To read your selection, Orbit briefly copies it with Ctrl+C and then restores your clipboard. A clipboard manager may record that copy.") + "\n",
        t("- Orbit keeps no history of your text.") + "\n",
        t("- Orbit checks GitHub for a newer version at startup and daily and downloads it in the background. It sends no data, asks before restarting, and you can turn it off in Settings.") + "\n",
        t("- Your API key is stored encrypted on this PC and is only sent to the provider.") + "\n\n",
        t("Open Settings from the tray icon to add your API key."),
    ]
    .concat();
    (
        t("Welcome to Orbit"),
        t("How Orbit handles your text"),
        body,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_notice_matches_orbit() {
        let (title, message, detail) = notice(UiLang::En);
        assert_eq!(title, "Welcome to Orbit");
        assert_eq!(message, "How Orbit handles your text");
        assert!(detail.starts_with("Orbit only acts when you press the shortcut and choose an action.\n\n- The selected text"));
        assert!(detail.ends_with("Open Settings from the tray icon to add your API key."));
        assert_eq!(detail.matches("\n- ").count(), 5);
    }

    #[test]
    fn other_languages_translate_it() {
        assert_ne!(notice(UiLang::Fr).0, "Welcome to Orbit");
        assert_ne!(notice(UiLang::Fa).0, "Welcome to Orbit");
    }
}
