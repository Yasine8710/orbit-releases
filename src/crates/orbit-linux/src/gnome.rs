//! Global shortcuts on GNOME's Wayland session. An app cannot grab keys there and older GNOME has no shortcuts portal, so each
//! one becomes a GNOME custom shortcut (Settings, Keyboard) that runs `orbit --key <id>`, which tells the running Orbit.
use gio::prelude::*;
use gtk::gdk::ModifierType;

const MEDIA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const LIST: &str = "custom-keybindings";
const OURS: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/orbit-";
/// Where GNOME keeps its own shortcuts.
const TAKEN: [&str; 5] = [
    MEDIA,
    "org.gnome.desktop.wm.keybindings",
    "org.gnome.shell.keybindings",
    "org.gnome.mutter.keybindings",
    "org.gnome.mutter.wayland.keybindings",
];

fn schema(name: &str) -> Option<gio::SettingsSchema> {
    gio::SettingsSchemaSource::default()?.lookup(name, true)
}

pub fn available() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    desktop.to_ascii_uppercase().contains("GNOME")
        && schema(MEDIA).is_some()
        && schema(CUSTOM).is_some()
}

fn path(id: u32) -> String {
    format!("{OURS}{id}/")
}

fn accelerator(mods: u16, keysym: u32) -> String {
    let m = ModifierType::from_bits_truncate(u32::from(mods & !64));
    let m = if mods & 64 != 0 {
        m | ModifierType::SUPER_MASK
    } else {
        m
    };
    gtk::accelerator_name(keysym, m)
        .map(String::from)
        .unwrap_or_default()
}

/// A GNOME shortcut that already uses this key.
fn taken(accel: &str) -> bool {
    let wanted = gtk::accelerator_parse(accel);
    TAKEN.iter().filter_map(|n| schema(n)).any(|s| {
        let set = gio::Settings::new(&s.id());
        s.list_keys().iter().any(|k| {
            set.value(k)
                .get::<Vec<String>>()
                .is_some_and(|v| v.iter().any(|a| gtk::accelerator_parse(a) == wanted))
        })
    })
}

fn paths(s: &gio::Settings) -> Vec<String> {
    s.value(LIST).get().unwrap_or_default()
}

/// Removes what an Orbit that did not end properly left behind, and, at the end, what this one added.
pub fn clear() {
    let s = gio::Settings::new(MEDIA);
    let (ours, others): (Vec<_>, Vec<_>) = paths(&s).into_iter().partition(|p| p.starts_with(OURS));
    if ours.is_empty() {
        return;
    }
    let _ = s.set_value(LIST, &others.to_variant());
    for p in ours {
        forget(&p);
    }
    gio::Settings::sync();
}

fn forget(path: &str) {
    let b = gio::Settings::with_path(CUSTOM, path);
    for k in ["name", "command", "binding"] {
        b.reset(k);
    }
}

pub fn bind(id: u32, mods: u16, keysym: u32) -> Result<(), String> {
    let accel = accelerator(mods, keysym);
    if taken(&accel) {
        return Err("That shortcut is used by GNOME.".into());
    }
    let p = path(id);
    let b = gio::Settings::with_path(CUSTOM, &p);
    let exe = crate::autostart::program().ok_or("Orbit's own path is unknown.")?;
    let command = format!(
        "{} --key {id}",
        gio::glib::shell_quote(&exe).to_string_lossy()
    );
    for (k, v) in [
        ("name", "Orbit"),
        ("command", &command),
        ("binding", &accel),
    ] {
        b.set_string(k, v).map_err(|e| e.to_string())?;
    }
    let s = gio::Settings::new(MEDIA);
    let mut list = paths(&s);
    if !list.contains(&p) {
        list.push(p);
        s.set_value(LIST, &list.to_variant())
            .map_err(|e| e.to_string())?;
    }
    gio::Settings::sync();
    Ok(())
}

pub fn unbind(id: u32) {
    let p = path(id);
    let s = gio::Settings::new(MEDIA);
    let mut list = paths(&s);
    list.retain(|x| *x != p);
    let _ = s.set_value(LIST, &list.to_variant());
    forget(&p);
    gio::Settings::sync();
}
