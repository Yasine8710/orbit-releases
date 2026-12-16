//! Pressing keys in other apps and taking a screenshot on Wayland. Keys go through GNOME's own remote input where it exists,
//! else the RemoteDesktop portal, which asks the user once and is remembered with a token. Screenshots go through the Screenshot
//! portal (GNOME asks once). Each call opens what it needs and closes it again. Call from a worker thread: a question waits.
use crate::theme::session_bus;
use gio::glib::{self, prelude::*, variant::ObjectPath, Variant, VariantDict};
use gio::prelude::FileExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
/// The user reads and answers the permission question.
const ANSWER: Duration = Duration::from_secs(60);

fn call(path: &str, iface: &str, method: &str, args: Variant) -> Option<Variant> {
    session_bus()?
        .call_sync(
            Some(DESKTOP),
            path,
            iface,
            method,
            Some(&args),
            None,
            gio::DBusCallFlags::NONE,
            5000,
            gio::Cancellable::NONE,
        )
        .ok()
}

fn token() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    format!(
        "orbit{}_{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    )
}

/// Where the portal answers a request: made from our bus name and the token, so it can be listened to before asking.
fn request_path(bus_name: &str, token: &str) -> String {
    let sender = bus_name.trim_start_matches(':').replace('.', "_");
    format!("{PATH}/request/{sender}/{token}")
}

/// Asks the portal something and waits for the answer. `args` gets the options, with the request's token already in them.
/// None when the user refused, the portal is missing or `wait` is over.
fn request(
    iface: &str,
    method: &str,
    options: VariantDict,
    args: impl FnOnce(Variant) -> Variant,
    wait: Duration,
) -> Option<VariantDict> {
    let bus = session_bus()?;
    let token = token();
    let path = request_path(&bus.unique_name()?, &token);
    options.insert("handle_token", &token);
    let ctx = glib::MainContext::new();
    ctx.with_thread_default(|| {
        let (tx, rx) = mpsc::channel();
        let sub = bus.signal_subscribe(
            Some(DESKTOP),
            Some("org.freedesktop.portal.Request"),
            Some("Response"),
            Some(&path),
            None,
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, _, v| {
                let _ = tx.send((v.child_value(0).get::<u32>(), v.child_value(1)));
            },
        );
        let asked = call(PATH, iface, method, args(options.end())).is_some();
        let until = Instant::now() + wait;
        let mut answer = None;
        while asked && answer.is_none() && Instant::now() < until {
            if !ctx.iteration(false) {
                std::thread::sleep(Duration::from_millis(5));
            }
            answer = rx.try_recv().ok();
        }
        bus.signal_unsubscribe(sub);
        match answer {
            Some((Some(0), results)) => Some(VariantDict::new(Some(&results))),
            _ => None,
        }
    })
    .ok()?
}

fn object(path: &str) -> Option<Variant> {
    Some(ObjectPath::try_from(path.to_owned()).ok()?.to_variant())
}

fn token_file() -> std::path::PathBuf {
    crate::paths::roaming()
        .join("orbit-rs")
        .join("portal-token")
}

/// Presses the keys together (modifiers first) in the app that has the keyboard. False when the user does not allow it.
pub fn press(keysyms: &[u32]) -> bool {
    mutter_press(keysyms).unwrap_or_else(|| portal_press(keysyms))
}

/// GNOME's own remote input (what its Remote Desktop setting uses), open to the user's session bus: no question to answer,
/// and the "being controlled" sign is on for a few milliseconds. None where it does not exist (KDE and others).
fn mutter_press(keysyms: &[u32]) -> Option<bool> {
    const NAME: &str = "org.gnome.Mutter.RemoteDesktop";
    const SESSION: &str = "org.gnome.Mutter.RemoteDesktop.Session";
    let bus = session_bus()?;
    let call = |path: &str, iface: &str, method: &str, args: Option<Variant>| {
        bus.call_sync(
            Some(NAME),
            path,
            iface,
            method,
            args.as_ref(),
            None,
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
        )
        .ok()
    };
    let made = call(
        "/org/gnome/Mutter/RemoteDesktop",
        NAME,
        "CreateSession",
        None,
    )?;
    let session = made.child_value(0).str()?.to_owned();
    if call(&session, SESSION, "Start", None).is_none() {
        call(&session, SESSION, "Stop", None);
        return None;
    }
    let key = |sym: u32, down: bool| {
        call(
            &session,
            SESSION,
            "NotifyKeyboardKeysym",
            Some((sym, down).to_variant()),
        )
    };
    let sent = keysyms.iter().all(|k| key(*k, true).is_some());
    for k in keysyms.iter().rev() {
        key(*k, false);
    }
    call(&session, SESSION, "Stop", None);
    Some(sent)
}

fn portal_press(keysyms: &[u32]) -> bool {
    let Some(session) = open_keyboard() else {
        return false;
    };
    let key = |sym: u32, down: bool| {
        let args = Variant::tuple_from_iter([
            object(&session)?,
            VariantDict::new(None).end(),
            (sym as i32).to_variant(),
            u32::from(down).to_variant(),
        ]);
        let sent = call(PATH, REMOTE, "NotifyKeyboardKeysym", args);
        std::thread::sleep(Duration::from_millis(8));
        sent
    };
    let sent = keysyms.iter().all(|k| key(*k, true).is_some());
    for k in keysyms.iter().rev() {
        key(*k, false);
    }
    call(
        &session,
        "org.freedesktop.portal.Session",
        "Close",
        ().to_variant(),
    );
    sent
}

fn open_keyboard() -> Option<String> {
    let o = VariantDict::new(None);
    o.insert("session_handle_token", token());
    let quick = Duration::from_secs(5);
    let one = |o: Variant| Variant::tuple_from_iter([o]);
    let made = request(REMOTE, "CreateSession", o, one, quick)?;
    let session: String = made.lookup("session_handle").ok()??;
    let handle = object(&session)?;

    let o = VariantDict::new(None);
    o.insert("types", 1u32); // keyboard
    o.insert("persist_mode", 2u32); // until the user takes the permission back
    if let Ok(t) = std::fs::read_to_string(token_file()) {
        o.insert("restore_token", t.trim());
    }
    let h = handle.clone();
    request(
        REMOTE,
        "SelectDevices",
        o,
        |o| Variant::tuple_from_iter([h, o]),
        quick,
    )?;
    let start = |o: Variant| Variant::tuple_from_iter([handle, "".to_variant(), o]);
    let started = request(REMOTE, "Start", VariantDict::new(None), start, ANSWER)?;
    if let Ok(Some(t)) = started.lookup::<String>("restore_token") {
        let file = token_file();
        let _ = std::fs::create_dir_all(file.parent()?);
        let _ = std::fs::write(file, t); // each start gives a new one
    }
    Some(session)
}

/// The whole desktop as one picture: (width, height, RGBA). The portal saves it to a file, which is deleted once read.
pub fn screenshot() -> Option<(u32, u32, Vec<u8>)> {
    let o = VariantDict::new(None);
    o.insert("interactive", false);
    let args = |o: Variant| Variant::tuple_from_iter(["".to_variant(), o]);
    let r = request(
        "org.freedesktop.portal.Screenshot",
        "Screenshot",
        o,
        args,
        ANSWER,
    )?;
    let uri: String = r.lookup("uri").ok()??;
    let path = gio::File::for_uri(&uri).path()?;
    let picture = gtk::gdk_pixbuf::Pixbuf::from_file(&path);
    let _ = std::fs::remove_file(&path);
    let p = picture.ok()?;
    let (w, h) = (p.width() as usize, p.height() as usize);
    let (row, n) = (p.rowstride() as usize, p.n_channels() as usize);
    let bytes = p.read_pixel_bytes();
    let mut rgba = Vec::with_capacity(w * h * 4);
    for line in bytes.chunks(row).take(h) {
        for px in line.get(..w * n)?.chunks_exact(n) {
            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
    }
    Some((w as u32, h as u32, rgba))
}

#[cfg(test)]
mod tests {
    use super::request_path;

    #[test]
    fn a_request_is_answered_on_a_path_made_from_the_bus_name() {
        assert_eq!(
            request_path(":1.42", "orbit7_0"),
            "/org/freedesktop/portal/desktop/request/1_42/orbit7_0"
        );
    }
}
