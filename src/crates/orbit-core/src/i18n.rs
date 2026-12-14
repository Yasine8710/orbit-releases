//! Interface translations. English text is the key, so pages and code keep reading as plain English and
//! anything missing simply stays English. `{x}` marks a part that changes. Ported from `i18n.ts`; the tables
//! in `data/i18n/` are generated from it by `scripts/gen-i18n.mjs`.
use regex::Regex;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiLang {
    En,
    Fr,
    Es,
    De,
    Ar,
}

pub const UI_LANGS: [(&str, &str); 5] = [
    ("en", "English"),
    ("fr", "Français"),
    ("es", "Español"),
    ("de", "Deutsch"),
    ("ar", "العربية"),
];

impl UiLang {
    pub fn code(self) -> &'static str {
        match self {
            UiLang::En => "en",
            UiLang::Fr => "fr",
            UiLang::Es => "es",
            UiLang::De => "de",
            UiLang::Ar => "ar",
        }
    }

    pub fn parse(code: &str) -> Option<UiLang> {
        Some(match code {
            "en" => UiLang::En,
            "fr" => UiLang::Fr,
            "es" => UiLang::Es,
            "de" => UiLang::De,
            "ar" => UiLang::Ar,
            _ => return None,
        })
    }

    pub fn is_rtl(self) -> bool {
        self == UiLang::Ar
    }
}

/// Maps a Windows locale such as "fr-FR" or "ar-SA" to a supported interface language; English otherwise.
pub fn locale_to_ui_lang(locale: &str) -> UiLang {
    let base = locale.to_lowercase();
    let base = base.split(['-', '_']).next().unwrap_or("");
    UiLang::parse(base).unwrap_or(UiLang::En)
}

pub fn resolve_ui_lang(setting: &str, locale: &str) -> UiLang {
    UiLang::parse(setting).unwrap_or_else(|| locale_to_ui_lang(locale))
}

#[derive(Deserialize)]
struct RawPattern {
    src: String,
    to: String,
    slots: Vec<String>,
}

#[derive(Deserialize)]
struct Raw {
    exact: Vec<(String, String)>,
    patterns: Vec<RawPattern>,
}

struct Pattern {
    re: Regex,
    to: String,
    slots: Vec<String>,
}

struct Table {
    exact: HashMap<String, String>,
    patterns: Vec<Pattern>,
}

/// The table as plain JSON, for the page-side translator.
pub fn table_json(lang: UiLang) -> &'static str {
    match lang {
        UiLang::En => r#"{"exact":[],"patterns":[]}"#,
        UiLang::Fr => include_str!("../../../../data/i18n/fr.json"),
        UiLang::Es => include_str!("../../../../data/i18n/es.json"),
        UiLang::De => include_str!("../../../../data/i18n/de.json"),
        UiLang::Ar => include_str!("../../../../data/i18n/ar.json"),
    }
}

fn table(lang: UiLang) -> &'static Table {
    static T: OnceLock<HashMap<UiLang, Table>> = OnceLock::new();
    &T.get_or_init(|| {
        [UiLang::En, UiLang::Fr, UiLang::Es, UiLang::De, UiLang::Ar]
            .into_iter()
            .map(|l| {
                let raw: Raw = serde_json::from_str(table_json(l)).expect("i18n table");
                let patterns = raw
                    .patterns
                    .into_iter()
                    .map(|p| Pattern {
                        re: Regex::new(&format!("(?s){}", p.src)).expect("i18n pattern"),
                        to: p.to,
                        slots: p.slots,
                    })
                    .collect();
                (
                    l,
                    Table {
                        exact: raw.exact.into_iter().collect(),
                        patterns,
                    },
                )
            })
            .collect()
    })[&lang]
}

/// Translates one English string. Unknown text comes back unchanged. `{x}` parts are translated too when they are known words.
pub fn tr(lang: UiLang, text: &str, vars: &[(&str, &str)]) -> String {
    let apply = |s: String| -> String {
        let mut out = s;
        for (k, v) in vars {
            out = out.replace(&format!("{{{k}}}"), v);
        }
        out
    };
    if lang == UiLang::En {
        return apply(text.to_string());
    }
    let t = table(lang);
    let trimmed = text.trim();
    if let Some(hit) = t.exact.get(trimmed) {
        return apply(text.replacen(trimmed, hit, 1));
    }
    for p in &t.patterns {
        let Some(m) = p.re.captures(trimmed) else {
            continue;
        };
        let mut out = p.to.clone();
        for (i, name) in p.slots.iter().enumerate() {
            let got = tr(lang, m.get(i + 1).map(|g| g.as_str()).unwrap_or(""), &[]);
            out = out.replace(&format!("{{{name}}}"), &got);
        }
        return apply(text.replacen(trimmed, &out, 1));
    }
    apply(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_unchanged_but_fills_variables() {
        assert_eq!(
            tr(UiLang::En, "Hello {name}", &[("name", "Ana")]),
            "Hello Ana"
        );
    }

    #[test]
    fn exact_strings_translate_and_keep_surrounding_space() {
        assert_eq!(tr(UiLang::Fr, "General", &[]), "Général");
        assert_eq!(tr(UiLang::Fr, " General ", &[]), " Général ");
        assert_eq!(tr(UiLang::De, "About", &[]), "Info");
    }

    #[test]
    fn unknown_text_stays_english() {
        assert_eq!(
            tr(UiLang::Ar, "No such string anywhere", &[]),
            "No such string anywhere"
        );
    }

    #[test]
    fn patterns_translate_with_slots() {
        // "Restart to install Orbit {version}" is one of Orbit's pattern rows.
        let fr = tr(UiLang::Fr, "Restart to install Orbit 1.2.3", &[]);
        assert_ne!(fr, "Restart to install Orbit 1.2.3");
        assert!(fr.contains("1.2.3"));
    }

    #[test]
    fn every_language_loads_with_the_same_size_tables() {
        for l in [UiLang::Fr, UiLang::Es, UiLang::De, UiLang::Ar] {
            let t = table(l);
            assert_eq!(t.exact.len(), 291, "{:?}", l);
            assert_eq!(t.patterns.len(), 29, "{:?}", l);
        }
    }

    #[test]
    fn locales_map_to_languages() {
        assert_eq!(locale_to_ui_lang("fr-FR"), UiLang::Fr);
        assert_eq!(locale_to_ui_lang("ar_SA"), UiLang::Ar);
        assert_eq!(locale_to_ui_lang("ja-JP"), UiLang::En);
        assert_eq!(locale_to_ui_lang(""), UiLang::En);
        assert_eq!(resolve_ui_lang("de", "fr-FR"), UiLang::De);
        assert_eq!(resolve_ui_lang("system", "es-ES"), UiLang::Es);
    }

    #[test]
    fn only_arabic_is_rtl() {
        assert!(UiLang::Ar.is_rtl());
        assert!(!UiLang::Fr.is_rtl());
    }
}
