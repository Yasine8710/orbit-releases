//! Same letters as Windows. The UI asks for Segoe UI, which Linux lacks; without it every window would use the desktop font
//! (DejaVu, Ubuntu, Cantarell) with other widths, and text would wrap and move. Selawik is Microsoft's open replacement with
//! Segoe UI's metrics (SIL OFL 1.1, `ui/assets/fonts/Selawik-OFL.txt`).
//! Orbit writes the fonts to its cache folder and points fontconfig at a private config that adds them and maps the Segoe UI
//! names to Selawik. Only Orbit and its WebKit processes see it: nothing is installed for other apps.
use std::path::{Path, PathBuf};

const FONTS: [(&str, &[u8]); 4] = [
    (
        "Selawik-Regular.ttf",
        include_bytes!("../../../ui/assets/fonts/Selawik-Regular.ttf"),
    ),
    (
        "Selawik-Semibold.ttf",
        include_bytes!("../../../ui/assets/fonts/Selawik-Semibold.ttf"),
    ),
    (
        "Selawik-Bold.ttf",
        include_bytes!("../../../ui/assets/fonts/Selawik-Bold.ttf"),
    ),
    (
        "Selawik-OFL.txt",
        include_bytes!("../../../ui/assets/fonts/Selawik-OFL.txt"),
    ),
];

/// The family names the UI's CSS asks for, in order.
const SEGOE: [&str; 3] = ["Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI"];

/// Call first thing in `main`, before GTK starts or any thread exists: it sets `FONTCONFIG_FILE` for this process and the
/// WebKit processes it starts. Does nothing if the folder cannot be written (the desktop font is used, as before).
pub fn prepare() {
    let Some(dir) = cache_dir() else { return };
    if write_fonts(&dir).is_err() {
        return;
    }
    let base = std::env::var_os("FONTCONFIG_FILE").map(PathBuf::from);
    let conf = dir.join("fonts.conf");
    let text = config(&dir, base.as_deref());
    if std::fs::read_to_string(&conf).ok().as_deref() != Some(text.as_str())
        && std::fs::write(&conf, &text).is_err()
    {
        return;
    }
    // Edition 2021: set_var is safe; it runs before any other thread starts (see above).
    std::env::set_var("FONTCONFIG_FILE", conf);
}

fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("orbit-rs").join("fonts"))
}

fn write_fonts(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, bytes) in FONTS {
        let p = dir.join(name);
        // Rewrite only when missing or different (a new Orbit version), so start-up stays a few stat calls.
        if std::fs::metadata(&p).map(|m| m.len()).ok() != Some(bytes.len() as u64) {
            std::fs::write(&p, bytes)?;
        }
    }
    Ok(())
}

/// The private fontconfig file: the user's own configuration first (or the system one), then Orbit's folder and the aliases.
/// `binding="strong"` makes WebKit accept Selawik as the font the page named.
fn config(dir: &Path, base: Option<&Path>) -> String {
    let include = base
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "/etc/fonts/fonts.conf".into());
    let aliases: String = SEGOE
        .iter()
        .map(|f| {
            format!(
                "  <alias binding=\"strong\"><family>{f}</family><prefer><family>Selawik</family></prefer></alias>\n"
            )
        })
        .collect();
    format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"urn:fontconfig:fonts.dtd\">\n<fontconfig>\n  <include ignore_missing=\"yes\">{}</include>\n  <dir>{}</dir>\n{aliases}</fontconfig>\n",
        xml(&include),
        xml(&dir.display().to_string())
    )
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_includes_the_base_adds_the_folder_and_maps_every_segoe_name() {
        let c = config(Path::new("/home/u/.cache/orbit-rs/fonts"), None);
        assert!(c.contains("<include ignore_missing=\"yes\">/etc/fonts/fonts.conf</include>"));
        assert!(c.contains("<dir>/home/u/.cache/orbit-rs/fonts</dir>"));
        for f in SEGOE {
            assert!(c.contains(&format!(
                "<family>{f}</family><prefer><family>Selawik</family>"
            )));
        }
        let own = config(Path::new("/a&b"), Some(Path::new("/home/u/my.conf")));
        assert!(own.contains(">/home/u/my.conf</include>") && own.contains("<dir>/a&amp;b</dir>"));
    }

    #[test]
    fn fonts_are_written_once_and_are_truetype() {
        let dir = std::env::temp_dir().join(format!("orbit-fonts-{}", std::process::id()));
        write_fonts(&dir).unwrap();
        for (name, bytes) in FONTS {
            assert_eq!(std::fs::read(dir.join(name)).unwrap(), bytes);
        }
        assert_eq!(&FONTS[0].1[..4], &[0, 1, 0, 0]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
