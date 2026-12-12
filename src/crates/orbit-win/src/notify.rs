//! Windows notifications, read through the system notification listener so the island can show them. Windows asks the user for
//! permission the first time; an app without package identity may not be allowed at all, which is reported as `Unavailable`.
use windows::core::Interface;
use windows::Foundation::Size;
use windows::Storage::Streams::{DataReader, IInputStream};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Allowed,
    /// The user said no (or Windows did).
    Denied,
    /// Not asked yet.
    Unspecified,
    /// Windows does not offer the listener to this kind of app.
    Unavailable,
}

fn init() {
    // SAFETY: COM is initialised for this thread (a repeat call is harmless).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn map(s: UserNotificationListenerAccessStatus) -> Access {
    if s == UserNotificationListenerAccessStatus::Allowed {
        Access::Allowed
    } else if s == UserNotificationListenerAccessStatus::Denied {
        Access::Denied
    } else {
        Access::Unspecified
    }
}

/// The current permission. With `ask` set, Windows shows its permission prompt when the user has not decided yet.
pub fn access(ask: bool) -> Access {
    init();
    let Ok(l) = UserNotificationListener::Current() else {
        return Access::Unavailable;
    };
    let now = match l.GetAccessStatus() {
        Ok(s) => map(s),
        Err(_) => return Access::Unavailable,
    };
    if now != Access::Unspecified || !ask {
        return now;
    }
    match l.RequestAccessAsync().and_then(|a| a.join()) {
        Ok(s) => map(s),
        Err(_) => Access::Unavailable,
    }
}

/// One notification.
#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub id: u32,
    /// The app's identity for starting it again (`shell:AppsFolder\<this>`); empty when Windows does not say.
    pub aumid: String,
    pub app: String,
    pub title: String,
    pub body: String,
    /// The sending app's logo as a data URL, only for apps the caller has not seen yet.
    pub logo: Option<String>,
}

/// The toasts in the notification centre now. The caller keeps the ids it has seen to tell new ones.
pub fn current(wants_logo: impl Fn(&str) -> bool) -> Vec<Toast> {
    init();
    let Ok(l) = UserNotificationListener::Current() else {
        return Vec::new();
    };
    let Some(list) = l
        .GetNotificationsAsync(NotificationKinds::Toast)
        .ok()
        .and_then(|a| a.join().ok())
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for n in list {
        let id = n.Id().unwrap_or(0);
        let aumid = n
            .AppInfo()
            .and_then(|a| a.AppUserModelId())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let logo = if wants_logo(&aumid) {
            n.AppInfo().ok().and_then(|a| logo_url(&a))
        } else {
            None
        };
        let app = n
            .AppInfo()
            .and_then(|a| a.DisplayInfo())
            .and_then(|d| d.DisplayName())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let mut texts: Vec<String> = Vec::new();
        let els = n
            .Notification()
            .and_then(|x| x.Visual())
            .and_then(|v| KnownNotificationBindings::ToastGeneric().and_then(|b| v.GetBinding(&b)))
            .and_then(|b| b.GetTextElements());
        if let Ok(els) = els {
            for e in els {
                if let Ok(t) = e.Text() {
                    let t = t.to_string();
                    if !t.trim().is_empty() {
                        texts.push(t);
                    }
                }
            }
        }
        let mut it = texts.into_iter();
        let title = it.next().unwrap_or_default();
        let body: String = it.collect::<Vec<_>>().join(" ");
        out.push(Toast {
            id,
            aumid,
            app,
            title,
            body,
            logo,
        });
    }
    out
}

/// Clears one notification from Windows' notification centre.
pub fn dismiss(id: u32) {
    init();
    if let Ok(l) = UserNotificationListener::Current() {
        let _ = l.RemoveNotification(id);
    }
}

/// The logo of the app that sent a notification, as a data URL, when Windows has one (up to 200 KB).
fn logo_url(app: &windows::ApplicationModel::AppInfo) -> Option<String> {
    use base64::Engine;
    let r = app
        .DisplayInfo()
        .ok()?
        .GetLogo(Size {
            Width: 64.0,
            Height: 64.0,
        })
        .ok()?;
    let stream = r.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 200_000 {
        return None;
    }
    let mime = stream.ContentType().ok()?.to_string();
    let reader = DataReader::CreateDataReader(&stream.cast::<IInputStream>().ok()?).ok()?;
    reader.LoadAsync(size as u32).ok()?.join().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}
