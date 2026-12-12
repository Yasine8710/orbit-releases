//! Preview of a result without opening another program. Pure parts only: which kind of preview a file gets, safe
//! validation (never outside the approved folders, same rules as opening), and a bounded plain-text head.
//! Pictures, PDF pages and video frames come from the Windows layer in the app.

use crate::open::{self, OpenError};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Text previews read at most this many bytes and show at most this many lines.
pub const TEXT_MAX_BYTES: usize = 64 * 1024;
pub const TEXT_MAX_LINES: usize = 60;
/// Longer lines are cut so a minified file cannot fill the pane.
pub const LINE_MAX_CHARS: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Text,
    Pdf,
    Video,
    /// No preview: the caller shows the file icon.
    None,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Text => "text",
            Kind::Pdf => "pdf",
            Kind::Video => "video",
            Kind::None => "none",
        }
    }
}

/// Plain text types. Formats that are binary containers or markup noise (office files, RTF) are not here.
const TEXT_EXTS: &[&str] = &[
    "txt", "md", "markdown", "csv", "tsv", "log", "json", "toml", "yaml", "yml", "xml", "html",
    "htm", "css", "js", "ts", "tsx", "jsx", "py", "rs", "java", "kt", "c", "h", "cpp", "hpp", "cs",
    "go", "php", "rb", "swift", "dart", "sh", "ps1", "sql", "ini", "cfg", "tex", "srt", "vtt",
    "bat", "cmd",
];

const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff"];
const VIDEO_EXTS: &[&str] = &[
    "mp4", "mkv", "mov", "avi", "wmv", "webm", "m4v", "mpg", "mpeg",
];

/// UTF-8, UTF-16 with a byte-order mark, else each byte as a Windows-1252-like character.
fn decode_text(b: &[u8]) -> String {
    let utf16 = |rest: &[u8], le: bool| {
        let u: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes(*c)
                } else {
                    u16::from_be_bytes(*c)
                }
            })
            .collect();
        String::from_utf16_lossy(&u)
    };
    if let Some(r) = b.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(r, true);
    }
    if let Some(r) = b.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(r, false);
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

pub fn kind_of(ext: &str) -> Kind {
    let e = ext.to_lowercase();
    if IMAGE_EXTS.contains(&e.as_str()) {
        Kind::Image
    } else if VIDEO_EXTS.contains(&e.as_str()) {
        Kind::Video
    } else if e == "pdf" {
        Kind::Pdf
    } else if TEXT_EXTS.contains(&e.as_str()) {
        Kind::Text
    } else {
        Kind::None
    }
}

/// The canonical path to preview, or why not. Same rules as opening: it must exist, lie inside an approved folder
/// and not pass through a link. Running a program is not involved, so the "needs confirm" flag is ignored.
pub fn validate(path: &Path, roots: &[PathBuf]) -> Result<PathBuf, OpenError> {
    open::validate(path, roots).map(|p| p.path)
}

#[derive(Debug, PartialEq, Eq)]
pub struct TextHead {
    pub text: String,
    /// More of the file exists than is shown.
    pub truncated: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TextError {
    Unreadable,
    /// Contains NUL bytes: not text, whatever the extension says.
    Binary,
}

/// Cut `text` to `max_lines` lines of at most `LINE_MAX_CHARS` characters.
pub fn clip_lines(text: &str, max_lines: usize) -> (String, bool) {
    let mut out = String::new();
    let mut truncated = false;
    for (n, line) in text.lines().enumerate() {
        if n >= max_lines {
            truncated = true;
            break;
        }
        if n > 0 {
            out.push('\n');
        }
        if line.chars().count() > LINE_MAX_CHARS {
            out.extend(line.chars().take(LINE_MAX_CHARS));
            out.push('…');
            truncated = true;
        } else {
            out.push_str(line);
        }
    }
    (out, truncated)
}

/// The first lines of a text file. Reads at most `TEXT_MAX_BYTES`, whatever the file size.
pub fn text_head(path: &Path) -> Result<TextHead, TextError> {
    let f = std::fs::File::open(crate::discovery::long(path)).map_err(|_| TextError::Unreadable)?;
    let mut buf = Vec::with_capacity(8192);
    f.take(TEXT_MAX_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|_| TextError::Unreadable)?;
    let cut = buf.len() > TEXT_MAX_BYTES;
    buf.truncate(TEXT_MAX_BYTES);
    // UTF-16 text has NUL bytes by design; it is told apart by its byte-order mark.
    let utf16 = buf.starts_with(&[0xFF, 0xFE]) || buf.starts_with(&[0xFE, 0xFF]);
    if !utf16 && buf.contains(&0) {
        return Err(TextError::Binary);
    }
    let (text, lines_cut) = clip_lines(&decode_text(&buf), TEXT_MAX_LINES);
    Ok(TextHead {
        text,
        truncated: cut || lines_cut,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn kinds_follow_the_extension() {
        assert_eq!(kind_of("PNG"), Kind::Image);
        assert_eq!(kind_of("mp4"), Kind::Video);
        assert_eq!(kind_of("pdf"), Kind::Pdf);
        assert_eq!(kind_of("rs"), Kind::Text);
        assert_eq!(kind_of("MD"), Kind::Text);
        assert_eq!(kind_of("docx"), Kind::None);
        assert_eq!(kind_of("exe"), Kind::None);
        assert_eq!(kind_of(""), Kind::None);
    }

    #[test]
    fn a_file_outside_the_approved_folders_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let inside = root.path().join("a.txt");
        let outside = other.path().join("b.txt");
        fs::write(&inside, "hi").unwrap();
        fs::write(&outside, "secret").unwrap();
        let roots = vec![root.path().to_path_buf()];
        assert!(validate(&inside, &roots).is_ok());
        assert_eq!(validate(&outside, &roots), Err(OpenError::Outside));
        assert_eq!(
            validate(&root.path().join("gone.txt"), &roots),
            Err(OpenError::Missing)
        );
        let sneaky = root
            .path()
            .join("..")
            .join(other.path().file_name().unwrap());
        assert_eq!(
            validate(&sneaky.join("b.txt"), &roots),
            Err(OpenError::Outside)
        );
        assert_eq!(validate(&inside, &[]), Err(OpenError::Outside));
    }

    #[test]
    fn only_the_first_sixty_lines_are_shown() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("long.txt");
        let body: String = (1..=200).map(|i| format!("line {i}\n")).collect();
        fs::write(&f, body).unwrap();
        let h = text_head(&f).unwrap();
        assert_eq!(h.text.lines().count(), TEXT_MAX_LINES);
        assert!(h.text.starts_with("line 1\n") && h.text.ends_with("line 60"));
        assert!(h.truncated);
        let short = d.path().join("short.txt");
        fs::write(&short, "one\ntwo\n").unwrap();
        let h = text_head(&short).unwrap();
        assert_eq!(h.text, "one\ntwo");
        assert!(!h.truncated);
    }

    #[test]
    fn a_huge_file_is_read_only_up_to_the_byte_cap() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("big.txt");
        // 3 MB on one line of letters: capped by bytes, then by line length
        fs::write(&f, "a".repeat(3 << 20)).unwrap();
        let h = text_head(&f).unwrap();
        assert!(h.truncated);
        assert!(
            h.text.chars().count() <= LINE_MAX_CHARS + 1,
            "{}",
            h.text.len()
        );
    }

    #[test]
    fn binary_missing_and_utf16_files_are_handled() {
        let d = tempfile::tempdir().unwrap();
        let bin = d.path().join("x.txt");
        fs::write(&bin, [b'a', 0, 1, 2, 3]).unwrap();
        assert_eq!(text_head(&bin), Err(TextError::Binary));
        assert_eq!(
            text_head(&d.path().join("none.txt")),
            Err(TextError::Unreadable)
        );
        let u16f = d.path().join("u.txt");
        let mut bytes = vec![0xFF, 0xFE];
        for c in "héllo".encode_utf16() {
            bytes.extend(c.to_le_bytes());
        }
        fs::write(&u16f, bytes).unwrap();
        assert_eq!(text_head(&u16f).unwrap().text, "héllo");
    }

    #[test]
    fn the_text_is_data_not_markup() {
        // the caller escapes it for the page; here it must come back byte for byte, never interpreted
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("p.html");
        fs::write(&f, "<script>alert(1)</script>").unwrap();
        assert_eq!(text_head(&f).unwrap().text, "<script>alert(1)</script>");
    }
}
