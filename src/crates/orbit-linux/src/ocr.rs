//! Screen text with Tesseract, on this PC only, like Windows' own OCR: the picture goes to `tesseract` through a pipe (no
//! temp file, no network, nothing logged). Without Tesseract the result is `NoEngine` and Orbit says how to install it;
//! the picture is never sent to an AI service instead (F-61).
pub use orbit_core::ocr_text::{tidy, OcrResult};
use std::io::Write;
use std::process::{Command, Stdio};

/// Reads the text in a PNG. Run it off the UI thread: it waits for Tesseract.
pub fn recognize_text(png: &[u8]) -> OcrResult {
    let Some(installed) = installed_languages() else {
        return OcrResult::NoEngine;
    };
    let langs = pick_languages(&installed, &crate::theme::user_locale());
    let Ok(mut child) = Command::new("tesseract")
        .args(["stdin", "stdout", "-l", &langs])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return OcrResult::NoEngine;
    };
    let wrote = child
        .stdin
        .take()
        .is_some_and(|mut i| i.write_all(png).is_ok());
    let Ok(out) = child.wait_with_output() else {
        return OcrResult::Failed;
    };
    if !wrote || !out.status.success() {
        return OcrResult::Failed;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    OcrResult::Text(tidy(&lines))
}

/// Tesseract's installed language packs, or None when Tesseract is missing.
fn installed_languages() -> Option<Vec<String>> {
    let out = Command::new("tesseract")
        .arg("--list-langs")
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .skip(1) // "List of available languages in ...:"
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty() && l != "osd")
            .collect(),
    )
}

/// The user's language plus English, as Windows uses the profile's languages: fewer languages read faster and better.
fn pick_languages(installed: &[String], locale: &str) -> String {
    let lang = locale.split('-').next().unwrap_or("").to_ascii_lowercase();
    let mine = match lang.as_str() {
        "fr" => "fra",
        "de" => "deu",
        "es" => "spa",
        "ar" => "ara",
        "it" => "ita",
        "pt" => "por",
        "ru" => "rus",
        "nl" => "nld",
        "tr" => "tur",
        "pl" => "pol",
        _ => "eng",
    };
    let has = |l: &str| installed.iter().any(|i| i == l);
    let mut out: Vec<&str> = [mine, "eng"].into_iter().filter(|l| has(l)).collect();
    out.dedup();
    if out.is_empty() {
        out.push(installed.first().map(String::as_str).unwrap_or("eng"));
    }
    out.join("+")
}

#[cfg(test)]
mod tests {
    use super::pick_languages;

    #[test]
    fn languages_follow_the_locale_and_what_is_installed() {
        let all = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(pick_languages(&all(&["eng", "fra"]), "fr-FR"), "fra+eng");
        assert_eq!(pick_languages(&all(&["eng"]), "fr-FR"), "eng");
        assert_eq!(pick_languages(&all(&["eng", "ara"]), "en-US"), "eng");
        assert_eq!(pick_languages(&all(&["deu"]), "en-US"), "deu");
        assert_eq!(pick_languages(&all(&["ara", "eng"]), "ar-TN"), "ara+eng");
    }
}
