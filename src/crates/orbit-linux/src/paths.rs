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

/// The portable zip is a Windows package; on Linux the AppImage runs without installing.
pub fn portable_data() -> Option<PathBuf> {
    None
}

/// Windows Store packages only; Linux packages update through their own channels.
pub fn packaged() -> bool {
    false
}

/// Base folder for settings and keys (Windows: `%APPDATA%`): `$XDG_CONFIG_HOME`, else `~/.config`.
pub fn roaming() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

/// Base folder for the web view's own data (Windows: `%LOCALAPPDATA%`): `$XDG_DATA_HOME`, else `~/.local/share`.
pub fn local() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}

/// An XDG base folder. A relative value is ignored, as the specification says. Never a relative path: without HOME, `/tmp`.
fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|h| h.is_absolute())
                .unwrap_or_else(std::env::temp_dir)
                .join(fallback)
        })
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

    #[test]
    fn base_folders_are_absolute() {
        assert!(roaming().is_absolute() && local().is_absolute());
    }
}
