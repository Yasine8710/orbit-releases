//! Screen text with Windows' own OCR (`Windows.Media.Ocr`, the user's installed OCR languages), in this process.
//! Local only: no network, no temp file, nothing logged.
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrResult {
    Text(String),
    /// No OCR language is installed in Windows.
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

fn run(png: &[u8]) -> windows::core::Result<OcrResult> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(png)?;
    writer.StoreAsync()?.join()?;
    writer.FlushAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() else {
        return Ok(OcrResult::NoEngine);
    };
    let bitmap = BitmapDecoder::CreateAsync(&stream)?
        .join()?
        .GetSoftwareBitmapAsync()?
        .join()?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut lines = vec![];
    for l in result.Lines()? {
        lines.push(l.Text()?.to_string());
    }
    Ok(OcrResult::Text(tidy(&lines)))
}

/// Reads the text in a PNG. Run it off the UI thread: it waits for WinRT.
pub fn recognize_text(png: &[u8]) -> OcrResult {
    run(png).unwrap_or(OcrResult::Failed)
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
