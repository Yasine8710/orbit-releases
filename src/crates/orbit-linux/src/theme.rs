//! Desktop theme and locale.
use gio::prelude::*;
use std::sync::OnceLock;
use std::time::Duration;

/// The panel holding the tray: GNOME's top bar (Ubuntu, Fedora) is dark in both themes; KDE's panel follows the color scheme.
pub fn taskbar_is_dark() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if desktop.to_ascii_uppercase().contains("KDE") {
        apps_use_dark()
    } else {
        true
    }
}

/// True when apps should draw dark: the desktop portal's `color-scheme` (GNOME, KDE and others), else a `:dark` GTK_THEME.
/// One D-Bus call in this process, cheap enough for the two-second theme check.
pub fn apps_use_dark() -> bool {
    portal_color_scheme()
        .map(|v| v == 1)
        .unwrap_or_else(|| gtk_theme_is_dark(&std::env::var("GTK_THEME").unwrap_or_default()))
}

pub(crate) fn session_bus() -> Option<&'static gio::DBusConnection> {
    static BUS: OnceLock<Option<gio::DBusConnection>> = OnceLock::new();
    BUS.get_or_init(|| gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok())
        .as_ref()
}

/// 0 no preference, 1 prefer dark, 2 prefer light. None when there is no portal.
fn portal_color_scheme() -> Option<u32> {
    let reply = session_bus()?
        .call_sync(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "Read",
            Some(&("org.freedesktop.appearance", "color-scheme").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            Duration::from_millis(300).as_millis() as i32,
            gio::Cancellable::NONE,
        )
        .ok()?;
    innermost_u32(&reply)
}

/// `Read` answers `(v)` holding `v` holding `u`; older portals add one more level. Unwraps until a u32.
fn innermost_u32(v: &gio::glib::Variant) -> Option<u32> {
    if let Some(n) = v.get::<u32>() {
        return Some(n);
    }
    // Checked first: as_variant on any other type logs a GLib CRITICAL, every 2 s with the theme poll.
    if let Some(inner) = v
        .is_type(gio::glib::VariantTy::VARIANT)
        .then(|| v.as_variant())
        .flatten()
    {
        return innermost_u32(&inner);
    }
    (v.is_container() && v.n_children() == 1).then(|| innermost_u32(&v.child_value(0)))?
}

fn gtk_theme_is_dark(theme: &str) -> bool {
    theme.to_ascii_lowercase().ends_with(":dark") || theme.to_ascii_lowercase().ends_with("-dark")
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
    use super::*;

    #[test]
    fn locale_tags() {
        assert_eq!(locale_tag("fr_FR.UTF-8"), "fr-FR");
        assert_eq!(locale_tag("ar_TN.UTF-8@x"), "ar-TN");
        assert_eq!(locale_tag("de"), "de");
        assert_eq!(locale_tag("C.UTF-8"), "");
        assert_eq!(locale_tag("POSIX"), "");
    }

    #[test]
    fn portal_answers_are_unwrapped() {
        use gio::glib::Variant;
        let one = Variant::from_variant(&1u32.to_variant());
        assert_eq!(
            innermost_u32(&Variant::tuple_from_iter([one.clone()])),
            Some(1)
        );
        let two = Variant::from_variant(&Variant::from_variant(&2u32.to_variant()));
        assert_eq!(innermost_u32(&Variant::tuple_from_iter([two])), Some(2));
        assert_eq!(innermost_u32(&"x".to_variant()), None);
    }

    #[test]
    fn gtk_theme_names() {
        assert!(gtk_theme_is_dark("Adwaita:dark") && gtk_theme_is_dark("Yaru-dark"));
        assert!(!gtk_theme_is_dark("Adwaita") && !gtk_theme_is_dark(""));
    }
}
