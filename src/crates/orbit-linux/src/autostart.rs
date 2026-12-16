//! Start at login: `~/.config/autostart/orbit-rs.desktop` (the XDG autostart folder every desktop reads). Nothing is written
//! without the user turning it on.
use std::path::{Path, PathBuf};

const FILE: &str = "orbit-rs.desktop";

/// Writes or removes the autostart entry for this program. Returns false if the file could not be written or removed.
pub fn set(enabled: bool) -> bool {
    let file = crate::paths::roaming().join("autostart").join(FILE);
    if !enabled {
        return match std::fs::remove_file(&file) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
    }
    let Some(exe) = program() else { return false };
    file.parent()
        .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
        && std::fs::write(&file, entry(&exe)).is_ok()
}

/// The file to start: an AppImage is mounted at a new path on every run, so its own path (`$APPIMAGE`) is used instead.
pub(crate) fn program() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::current_exe().ok())
}

fn entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Orbit\nComment=AI at your cursor\nExec={}\nIcon=orbit-rs\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exec_quote(&exe.display().to_string())
    )
}

/// Quoting for an Exec key (Desktop Entry spec): inside double quotes, `"`, `` ` ``, `$` and `\` get a backslash, and that
/// backslash is doubled again because the value is itself an escaped string.
fn exec_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push_str("\\\\");
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// A development build must never register itself: it would point at a throwaway target folder.
pub fn is_installed_build() -> bool {
    program()
        .map(|p| !p.components().any(|c| c.as_os_str() == "target"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_starts_this_program() {
        let e = entry(Path::new("/opt/Orbit RS/orbit"));
        assert!(e.starts_with("[Desktop Entry]\nType=Application\n"));
        assert!(e.contains("Exec=\"/opt/Orbit RS/orbit\"\n"));
    }

    #[test]
    fn exec_quoting_escapes_the_reserved_characters() {
        assert_eq!(exec_quote("/a/b"), "\"/a/b\"");
        assert_eq!(exec_quote("/a/$x`y\"z"), "\"/a/\\\\$x\\\\`y\\\\\"z\"");
    }
}
