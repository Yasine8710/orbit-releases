//! Search-key folding: case, accents and separators are removed so "Café_Résumé-Final.PDF" and "cafe resume final pdf" match.

use unicode_normalization::UnicodeNormalization;

fn is_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036f}' | '\u{064b}'..='\u{065f}' | '\u{0670}' | '\u{06d6}'..='\u{06ed}' | '\u{0640}')
}

/// Lowercase, strip accents and Arabic diacritics, split camelCase, turn every non-alphanumeric run into one space.
pub fn fold(s: &str) -> String {
    let mut spaced = String::with_capacity(s.len() + 8);
    let mut prev: Option<char> = None;
    for c in s.chars() {
        if let Some(p) = prev {
            if p.is_lowercase() && c.is_uppercase()
                || p.is_alphanumeric() && c.is_alphanumeric() && p.is_numeric() != c.is_numeric()
            {
                spaced.push(' ');
            }
        }
        spaced.push(c);
        prev = Some(c);
    }
    let mut out = String::with_capacity(spaced.len());
    let mut gap = true;
    for c in spaced
        .nfd()
        .filter(|c| !is_mark(*c))
        .flat_map(|c| c.to_lowercase())
    {
        if c.is_alphanumeric() {
            out.push(c);
            gap = false;
        } else if !gap {
            out.push(' ');
            gap = true;
        }
    }
    out.truncate(out.trim_end().len());
    out
}

#[cfg(test)]
mod tests {
    use super::fold;

    #[test]
    fn folds_case_accents_and_separators() {
        assert_eq!(fold("Café_Résumé-Final.PDF"), "cafe resume final pdf");
        assert_eq!(fold("  Rapport   2024 (v2).docx "), "rapport 2024 v 2 docx");
    }

    #[test]
    fn splits_camel_case_and_digits() {
        assert_eq!(fold("myReactPortfolio"), "my react portfolio");
        assert_eq!(fold("IMG_3928.jpg"), "img 3928 jpg");
        assert_eq!(fold("report2024final"), "report 2024 final");
    }

    #[test]
    fn arabic_diacritics_and_unicode_forms_match() {
        assert_eq!(fold("تَقْرِير"), fold("تقرير"));
        assert_eq!(fold("e\u{301}te\u{301}"), fold("été"));
        assert_eq!(fold("日本語 メモ"), "日本語 メモ");
    }

    #[test]
    fn empty_and_symbol_only_inputs() {
        assert_eq!(fold(""), "");
        assert_eq!(fold("---___"), "");
    }
}
