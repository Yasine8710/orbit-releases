//! Streaming helpers. Lines are cut from raw bytes, so a multi-byte character split across
//! network chunks is never damaged (a lossy decode per chunk would corrupt it).
use crate::{ErrorKind, ProviderError};
use futures_util::StreamExt;

#[derive(Default)]
pub struct LineSplitter {
    buf: Vec<u8>,
}

impl LineSplitter {
    /// Complete lines in `chunk`, without the trailing `\n` or `\r`.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(chunk);
        let mut out = vec![];
        while let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=i).collect();
            out.push(decode(&line[..line.len() - 1]));
        }
        out
    }

    /// The unfinished last line, if any.
    pub fn finish(&mut self) -> Option<String> {
        if self.buf.is_empty() {
            None
        } else {
            let line = std::mem::take(&mut self.buf);
            Some(decode(&line))
        }
    }
}

fn decode(b: &[u8]) -> String {
    let b = b.strip_suffix(b"\r").unwrap_or(b);
    String::from_utf8_lossy(b).into_owned()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// `data:` lines (Anthropic, OpenAI, Gemini)
    Sse,
    /// one JSON object per line (Ollama)
    Ndjson,
}

/// Feeds every text delta of a streamed response to `on_delta` and returns the whole text.
pub async fn stream_text(
    res: reqwest::Response,
    mode: Mode,
    delta: impl Fn(&str) -> Result<String, ProviderError>,
    on_delta: &mut (dyn FnMut(&str) + Send),
) -> Result<String, ProviderError> {
    let mut text = String::new();
    let mut lines = LineSplitter::default();
    let mut body = res.bytes_stream();
    let mut handle = |line: String, text: &mut String| -> Result<(), ProviderError> {
        let data = match mode {
            Mode::Sse => match line.strip_prefix("data:") {
                Some(d) => d.trim().to_string(),
                None => return Ok(()),
            },
            Mode::Ndjson => line,
        };
        let d = delta(&data)?;
        if !d.is_empty() {
            text.push_str(&d);
            on_delta(&d);
        }
        Ok(())
    };
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|_| {
            ProviderError::new(ErrorKind::Network, "Network error. Check your connection.")
        })?;
        for l in lines.push(&chunk) {
            handle(l, &mut text)?;
        }
    }
    if let Some(l) = lines.finish() {
        handle(l, &mut text)?;
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_lines_across_chunks() {
        let mut s = LineSplitter::default();
        assert_eq!(s.push(b"data: a\r\ndata"), vec!["data: a"]);
        assert_eq!(s.push(b": b\n\n"), vec!["data: b", ""]);
        assert_eq!(s.finish(), None);
    }

    #[test]
    fn keeps_multibyte_characters_split_between_chunks() {
        let bytes = "data: \u{645}\u{631}\u{62d}\u{628}\u{627}\n"
            .as_bytes()
            .to_vec();
        let mut s = LineSplitter::default();
        let mut got = vec![];
        for b in bytes.chunks(1) {
            got.extend(s.push(b));
        }
        assert_eq!(got, vec!["data: \u{645}\u{631}\u{62d}\u{628}\u{627}"]);
    }

    #[test]
    fn last_line_without_newline_is_returned() {
        let mut s = LineSplitter::default();
        assert!(s.push(b"tail\r").is_empty());
        assert_eq!(s.finish().as_deref(), Some("tail"));
    }
}
