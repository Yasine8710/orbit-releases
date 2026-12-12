//! Orbit Find settings, stored in `find.json` next to Orbit's own settings. Every field has a default, unknown or invalid
//! values fall back to it, and nothing here is secret. Older files with index settings still load: those keys are ignored.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FindConfig {
    /// Orbit Find answers searches through Windows Search. Switch it off and nothing runs.
    pub enabled: bool,
    pub shortcut: String,
    /// Read a short summary of the results aloud after a spoken search.
    pub speak_results: bool,
    /// Let a language model read the user's own words for hard requests (never file names or contents). Off by default.
    pub llm_fallback: bool,
}

impl Default for FindConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            shortcut: "Control+Alt+Q".into(),
            speak_results: false,
            llm_fallback: false,
        }
    }
}

impl FindConfig {
    /// Read from JSON text; anything unusable gives the defaults for that field, never an error.
    pub fn from_json(text: &str) -> FindConfig {
        serde_json::from_str(text).unwrap_or_else(|_| {
            // One bad field must not reset the rest: keep every field that parses.
            let mut c = FindConfig::default();
            if let Ok(serde_json::Value::Object(m)) =
                serde_json::from_str::<serde_json::Value>(text)
            {
                for (k, v) in m {
                    let mut probe = serde_json::to_value(&c).unwrap_or_default();
                    if let Some(o) = probe.as_object_mut() {
                        o.insert(k, v);
                    }
                    if let Ok(next) = serde_json::from_value::<FindConfig>(probe) {
                        c = next;
                    }
                }
            }
            c
        })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_send_nothing_without_consent() {
        let c = FindConfig::default();
        assert!(c.enabled && !c.llm_fallback && !c.speak_results);
    }

    #[test]
    fn partial_and_empty_json_fill_in_defaults() {
        assert_eq!(FindConfig::from_json("{}"), FindConfig::default());
        assert_eq!(FindConfig::from_json(""), FindConfig::default());
    }

    #[test]
    fn old_index_settings_are_ignored_and_one_bad_field_does_not_reset_the_others() {
        let c = FindConfig::from_json(
            r#"{"enabled": false, "wholePc": true, "profile": "low", "roots": ["C:/x"], "speakResults": "maybe", "llmFallback": true}"#,
        );
        assert!(!c.enabled && c.llm_fallback && !c.speak_results);
    }
}
