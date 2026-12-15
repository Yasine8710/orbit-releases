//! Desktop theme and locale. Dark mode is read in #28.

/// The panel holding the tray. shortcut: true (Ubuntu's and GNOME's top bar are dark in both themes); #28 reads KDE's panel.
pub fn taskbar_is_dark() -> bool {
    true
}

pub fn apps_use_dark() -> bool {
    false
}

/// The user's locale as a BCP 47 tag, such as "fr-FR", from `LC_ALL`, `LC_MESSAGES` or `LANG`. Empty if unset or "C".
pub fn user_locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
        .map(|v| locale_tag(&v))
        .unwrap_or_default()
}

/// "fr_FR.UTF-8@euro" -> "fr-FR". "C" and "POSIX" -> "".
fn locale_tag(v: &str) -> String {
    let base = v.split(['.', '@']).next().unwrap_or("");
    if base.is_empty() || base == "C" || base == "POSIX" {
        return String::new();
    }
    base.replace('_', "-")
}

#[cfg(test)]
mod tests {
    use super::locale_tag;

    #[test]
    fn locale_tags() {
        assert_eq!(locale_tag("fr_FR.UTF-8"), "fr-FR");
        assert_eq!(locale_tag("ar_TN.UTF-8@x"), "ar-TN");
        assert_eq!(locale_tag("de"), "de");
        assert_eq!(locale_tag("C.UTF-8"), "");
        assert_eq!(locale_tag("POSIX"), "");
    }
}
