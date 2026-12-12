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
            // Orbit's own 291 strings and 29 patterns, plus Orbit Find's (scripts/add-find-i18n.py) and Orbit Bar's (scripts/add-bar-i18n.py).
            assert_eq!(t.exact.len(), 291 + 101 + 211, "{:?}", l);
            assert_eq!(t.patterns.len(), 29 + 6 + 2, "{:?}", l);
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

    const BAR_HTML: &str = include_str!("../../../ui/bar/bar.html");
    const SETTINGS_HTML: &str = include_str!("../../../ui/settings/settings.html");
    const BAR_STRINGS: &str = include_str!("../../../../scripts/bar-i18n.json");
    const OTHER_LANGS: [UiLang; 4] = [UiLang::Fr, UiLang::Es, UiLang::De, UiLang::Ar];

    /// Every English text the Orbit Bar page and its Settings tab can show: fixed text and attributes, text passed to `__t`, and
    /// the module list of the Settings tab.
    fn bar_texts() -> Vec<String> {
        let section = &SETTINGS_HTML[SETTINGS_HTML.find("<section id=\"p-bar\"").unwrap()
            ..SETTINGS_HTML.find("<section id=\"p-history\"").unwrap()];
        let body = &BAR_HTML[BAR_HTML.find("<body").unwrap()..BAR_HTML.find("<script").unwrap()];
        let text = Regex::new(r">([^<>]+)<").unwrap();
        let attr = Regex::new(r#"(?:title|aria-label)="([^"]+)""#).unwrap();
        let call = Regex::new(r#"__t\("((?:[^"\\]|\\.)*)""#).unwrap();
        let module = Regex::new(r#"\["[a-z]+", "([^"]+)", "([^"]*)"\]"#).unwrap();
        let mut out = Vec::new();
        for chunk in [section, body] {
            for re in [&text, &attr] {
                for c in re.captures_iter(chunk) {
                    out.push(c[1].split_whitespace().collect::<Vec<_>>().join(" "));
                }
            }
        }
        for c in call
            .captures_iter(BAR_HTML)
            .chain(call.captures_iter(SETTINGS_HTML))
        {
            out.push(c[1].replace("\\\"", "\""));
        }
        for c in module.captures_iter(SETTINGS_HTML) {
            out.push(c[1].to_string());
            out.push(c[2].to_string());
        }
        out.retain(|t| t.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 2);
        out.sort();
        out.dedup();
        out
    }

    fn knows(lang: UiLang, text: &str) -> bool {
        let t = table(lang);
        t.exact.contains_key(text) || t.patterns.iter().any(|p| p.re.is_match(text))
    }

    #[test]
    fn every_orbit_bar_text_is_translated_in_every_language() {
        let texts = bar_texts();
        assert!(texts.len() > 100, "found only {} texts", texts.len());
        for lang in OTHER_LANGS {
            let missing: Vec<&String> = texts.iter().filter(|t| !knows(lang, t)).collect();
            assert!(missing.is_empty(), "{}: missing {missing:?}", lang.code());
        }
    }

    #[test]
    fn every_orbit_bar_string_has_a_text_in_each_language() {
        let raw: serde_json::Value = serde_json::from_str(BAR_STRINGS).unwrap();
        for row in raw["exact"].as_array().unwrap() {
            let row = row.as_array().unwrap();
            assert_eq!(row.len(), 5, "{row:?}");
            assert!(
                row.iter().all(|c| !c.as_str().unwrap_or("").is_empty()),
                "{row:?}"
            );
            let key = row[0].as_str().unwrap();
            for (i, lang) in OTHER_LANGS.into_iter().enumerate() {
                assert_eq!(
                    tr(lang, key, &[]),
                    row[i + 1].as_str().unwrap(),
                    "{} / {key}",
                    lang.code()
                );
            }
        }
    }

    #[test]
    fn orbit_bar_parts_keep_their_placeholders_in_every_language() {
        let raw: serde_json::Value = serde_json::from_str(BAR_STRINGS).unwrap();
        let slot = Regex::new(r"\{\w+\}").unwrap();
        for row in raw["exact"].as_array().unwrap() {
            let row: Vec<&str> = row
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c.as_str().unwrap())
                .collect();
            let mut want: Vec<&str> = slot.find_iter(row[0]).map(|m| m.as_str()).collect();
            want.sort();
            for text in &row[1..] {
                let mut got: Vec<&str> = slot.find_iter(text).map(|m| m.as_str()).collect();
                got.sort();
                assert_eq!(got, want, "{}", row[0]);
            }
        }
    }

    #[test]
    fn battery_messages_translate_with_their_numbers() {
        assert_eq!(tr(UiLang::Fr, "15% left", &[]), "15 % restant");
        assert_eq!(
            tr(UiLang::De, "9% left, plug in soon", &[]),
            "noch 9 %, bald anschließen"
        );
        assert_eq!(tr(UiLang::En, "15% left", &[]), "15% left");
    }
}
