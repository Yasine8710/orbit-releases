//! Known folders.
use std::path::PathBuf;

/// The user's Pictures folder: `XDG_PICTURES_DIR` from `~/.config/user-dirs.dirs` (it may be renamed or translated), else `~/Pictures`.
pub fn pictures() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let dirs = std::fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    Some(pictures_from(&dirs, &home))
}

fn pictures_from(user_dirs: &str, home: &std::path::Path) -> PathBuf {
    for line in user_dirs.lines() {
        if let Some(v) = line.trim().strip_prefix("XDG_PICTURES_DIR=") {
            let v = v.trim().trim_matches('"');
            let p = match v.strip_prefix("$HOME") {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => PathBuf::from(v),
            };
            if p.is_absolute() && p != home {
                return p;
            }
        }
    }
    home.join("Pictures")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn reads_the_xdg_pictures_dir() {
        let home = Path::new("/home/u");
        assert_eq!(
            pictures_from("XDG_PICTURES_DIR=\"$HOME/Images\"\n", home),
            home.join("Images")
        );
        assert_eq!(
            pictures_from("# c\nXDG_PICTURES_DIR=\"/data/pics\"", home),
            PathBuf::from("/data/pics")
        );
        // Pointing at home itself means "disabled" in xdg-user-dirs: fall back.
        assert_eq!(
            pictures_from("XDG_PICTURES_DIR=\"$HOME/\"", home),
            home.join("Pictures")
        );
        assert_eq!(pictures_from("", home), home.join("Pictures"));
    }
}
