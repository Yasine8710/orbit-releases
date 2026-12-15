//! Screen text results and the tidy-up of recognised lines. Shared by the Windows and Linux layers.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrResult {
    Text(String),
    /// No OCR engine: no OCR language installed in Windows, Tesseract missing on Linux.
    NoEngine,
    Failed,
}

/// Lines joined, CRLF made LF, runs of blank lines folded to one, trimmed.
pub fn tidy(lines: &[String]) -> String {
    let joined = lines.join("\n").replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(joined.len());
    let mut newlines = 0;
    for c in joined.chars() {
        if c == '\n' {
            newlines += 1;
            if newlines <= 2 {
                out.push(c);
            }
        } else {
            newlines = 0;
            out.push(c);
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_folds_blank_runs_and_trims() {
        let lines = vec![
            "  one".to_string(),
            "".to_string(),
            "".to_string(),
            "".to_string(),
            "two  ".to_string(),
        ];
        assert_eq!(tidy(&lines), "one\n\ntwo");
        assert_eq!(tidy(&[]), "");
        assert_eq!(tidy(&["a\r\nb".to_string()]), "a\nb");
    }
}
