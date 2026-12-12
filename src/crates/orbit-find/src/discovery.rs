//! File categories and long-path handling shared by the query reader, the opener and the preview.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Document,
    Image,
    Video,
    Audio,
    Code,
    Archive,
    Other,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Document => "document",
            Category::Image => "image",
            Category::Video => "video",
            Category::Audio => "audio",
            Category::Code => "code",
            Category::Archive => "archive",
            Category::Other => "other",
        }
    }

    pub fn from_ext(ext: &str) -> Category {
        match ext {
            "pdf" | "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "markdown" | "ppt" | "pptx"
            | "odp" | "xls" | "xlsx" | "ods" | "csv" | "epub" | "tex" => Category::Document,
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "heif"
            | "svg" | "ico" | "avif" => Category::Image,
            "mp4" | "mkv" | "mov" | "avi" | "wmv" | "webm" | "m4v" | "flv" | "mpg" | "mpeg" => {
                Category::Video
            }
            "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" => Category::Audio,
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "java" | "kt" | "c" | "h" | "cpp"
            | "hpp" | "cs" | "go" | "php" | "rb" | "swift" | "dart" | "sh" | "ps1" | "sql"
            | "html" | "css" | "json" | "toml" | "yaml" | "yml" | "xml" | "sln" | "csproj" => {
                Category::Code
            }
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" => Category::Archive,
            _ => Category::Other,
        }
    }
}

/// Windows paths over 259 characters need the `\\?\` prefix. No-op elsewhere or when already prefixed.
pub fn long(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.as_os_str().to_string_lossy();
        if s.len() >= 240 && !s.starts_with(r"\\?\") && path.is_absolute() {
            return PathBuf::from(format!(r"\\?\{}", s));
        }
    }
    path.to_path_buf()
}
