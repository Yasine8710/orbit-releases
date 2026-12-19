//! Update check: GitHub releases of `Yasine8710/orbit` tagged `rs-v<version>`, downloaded in the background and verified against
//! the SHA-256 GitHub publishes for the asset, then installed by the installer when the user chooses to restart.
//! Sends nothing but a User-Agent; any failure is silent. Off means no request at all. Ported from `update-check.ts`.
use crate::{App, Ev};
use futures_util::StreamExt;
use orbit_core::update::{
    is_newer, newest, next_state, should_remind, Release, UpdateEvent, UpdateState, API,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::Duration;
use tao::event_loop::EventLoopWindowTarget;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const FIRST_CHECK: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(10);
/// An installer is a few megabytes; anything near this is not one.
const MAX_BYTES: u64 = 200 * 1024 * 1024;

pub struct UpdState {
    pub state: UpdateState,
    pub available: Option<Release>,
    pub installer: Option<PathBuf>,
    busy: bool,
}

impl Default for UpdState {
    fn default() -> Self {
        // "checking" until the first check finishes.
        UpdState {
            state: UpdateState::Checking,
            available: None,
            installer: None,
            busy: false,
        }
    }
}

/// Starts the schedule: a first check shortly after launch, then daily.
pub fn schedule(proxy: tao::event_loop::EventLoopProxy<Ev>) {
    if crate::sys::paths::packaged() {
        return; // the Store updates its own packages; an app that replaces itself breaks Store policy
    }
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            if proxy.send_event(Ev::UpdateCheck(None)).is_err() {
                break;
            }
            std::thread::sleep(EVERY);
        }
    });
}

async fn fetch_newest(client: &reqwest::Client) -> Result<Option<Release>, ()> {
    let res = client
        .get(API)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", format!("Orbit-RS/{CURRENT}"))
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|_| ())?;
    if !res.status().is_success() {
        return Err(()); // offline, rate-limited or an unreadable answer: the next check tries again
    }
    let v: Value = res.json().await.map_err(|_| ())?;
    Ok(newest(&v).filter(|r| is_newer(CURRENT, &r.version)))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads the installer next to the app's data and checks its SHA-256 before it is ever run.
async fn download(client: &reqwest::Client, dir: PathBuf, r: Release) -> Result<PathBuf, String> {
    let want = r.sha256.clone().ok_or("The release carries no checksum.")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("Orbit-RS-Setup-{}.exe", r.version));
    let res = client
        .get(&r.download)
        .header("User-Agent", format!("Orbit-RS/{CURRENT}"))
        .send()
        .await
        .map_err(|_| "Download failed.")?;
    if !res.status().is_success() {
        return Err("Download failed.".into());
    }
    let mut hasher = Sha256::new();
    let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut total = 0u64;
    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| "Download failed.")?;
        total += chunk.len() as u64;
        if total > MAX_BYTES {
            let _ = std::fs::remove_file(&path);
            return Err("Download too large.".into());
        }
        hasher.update(&chunk);
        std::io::Write::write_all(&mut file, &chunk).map_err(|e| e.to_string())?;
    }
    drop(file);
    if hex(&hasher.finalize()) != want {
        let _ = std::fs::remove_file(&path);
        return Err("The download did not match its checksum.".into());
    }
    Ok(path)
}

impl App {
    fn step(&mut self, e: UpdateEvent) {
        self.upd.state = next_state(self.upd.state, e);
    }

    pub(crate) fn update_status(&self) -> Value {
        let mut v = json!({"state": self.upd.state.as_str(), "current": CURRENT, "store": crate::sys::paths::packaged()});
        if let Some(r) = &self.upd.available {
            v["latest"] = json!(r.version);
        }
        v
    }

    /// A check, scheduled or asked for. `resolve` is a Settings page waiting for the answer.
    pub(crate) fn update_check(&mut self, resolve: Option<u64>) {
        if crate::sys::paths::packaged() || !self.shared.store.load_settings().check_updates {
            self.step(UpdateEvent::Disabled);
            self.upd.available = None;
            self.upd.installer = None;
            self.refresh_tray_update();
            return self.settings_resolve(resolve, self.update_status());
        }
        if self.upd.busy {
            return self.settings_resolve(resolve, self.update_status());
        }
        self.upd.busy = true;
        self.step(UpdateEvent::Check);
        let proxy = self.proxy.clone();
        self.rt.spawn(async move {
            let r = fetch_newest(&reqwest::Client::new()).await;
            let _ = proxy.send_event(Ev::UpdateResult(resolve, r));
        });
    }

    pub(crate) fn update_result(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        resolve: Option<u64>,
        r: Result<Option<Release>, ()>,
    ) {
        let _ = target;
        match r {
            Err(()) => {
                self.upd.busy = false;
                self.step(UpdateEvent::Error);
            }
            Ok(None) => {
                self.upd.busy = false;
                self.step(UpdateEvent::None);
                if self.upd.state != UpdateState::Ready {
                    self.upd.available = None;
                }
            }
            Ok(Some(mut rel)) => {
                #[cfg(target_os = "linux")]
                {
                    // Linux updates through the user's own package tool: point to the file Orbit was installed from.
                    rel.sha256 = None;
                    rel.download = orbit_core::update::linux_download(&rel, linux_package());
                }
                if crate::sys::paths::portable_data().is_some() {
                    // The Windows installer cannot update a portable copy: only point to the release page.
                    rel.sha256 = None;
                    rel.download = rel.page.clone();
                }
                let new = self.upd.available.as_ref().map(|a| a.version.as_str())
                    != Some(rel.version.as_str());
                if rel.sha256.is_some() {
                    self.step(UpdateEvent::Found);
                    self.upd.available = Some(rel.clone());
                    if new || self.upd.installer.is_none() {
                        let (client, dir, proxy) = (
                            reqwest::Client::new(),
                            self.shared.store.dir.join("updates"),
                            self.proxy.clone(),
                        );
                        self.rt.spawn(async move {
                            let r = download(&client, dir, rel).await;
                            let _ = proxy.send_event(Ev::UpdateDownloaded(r));
                        });
                    } else {
                        self.upd.busy = false;
                    }
                } else {
                    // A newer release we can only point to: no checksum, so nothing is downloaded or run for the user.
                    self.upd.busy = false;
                    self.step(UpdateEvent::Notice);
                    self.upd.available = Some(rel);
                }
            }
        }
        self.refresh_tray_update();
        self.settings_resolve(resolve, self.update_status());
    }

    pub(crate) fn update_downloaded(&mut self, r: Result<PathBuf, String>) {
        self.upd.busy = false;
        match r {
            Ok(path) => {
                self.upd.installer = Some(path);
                self.step(UpdateEvent::Downloaded);
                self.refresh_tray_update();
                let Some(rel) = self.upd.available.clone() else {
                    return;
                };
                let now = now_ms();
                let last = self.shared.store.last_reminder();
                if should_remind(
                    last.as_ref().map(|(v, at)| (v.as_str(), *at)),
                    &rel.version,
                    now,
                ) {
                    self.remind(rel.version);
                }
            }
            Err(_) => {
                // The download broke (offline, blocked, bad hash): fall back to the notice so the user can still fetch the installer.
                self.step(UpdateEvent::Error);
                self.upd.available = None;
                self.refresh_tray_update();
            }
        }
    }

    /// Asks the user to restart now. "Later" is the default so a stray Enter cannot restart Orbit.
    fn remind(&mut self, version: String) {
        let (shared, lang) = (self.shared.clone(), self.ui_lang);
        std::thread::spawn(move || {
            let t = |s: &str| orbit_core::i18n::tr(lang, s, &[]);
            let message = orbit_core::i18n::tr(
                lang,
                "Orbit {version} is ready to install",
                &[("version", &version)],
            );
            let detail = format!("{}\n\n{}: {}   {}: {}", t("Restart Orbit to finish updating. If you choose Later, the update installs when you quit Orbit."), t("Restart now"), "Yes", t("Later"), "No");
            if crate::sys::dialog::ask_yes_no(&t("Orbit update"), &message, &detail) {
                let _ = shared.proxy.send_event(Ev::ApplyUpdate);
            } else {
                shared.store.remember_later(&version, now_ms());
            }
        });
    }

    /// Restarts into a downloaded update; without one opens the release page instead.
    pub(crate) fn update_open(&mut self) {
        if self.upd.state == UpdateState::Ready {
            self.apply_update();
        } else if let Some(r) = &self.upd.available {
            crate::sys::shell::open_url(&r.download);
        }
    }

    /// The installer runs silently once Orbit has exited, then starts the new version.
    pub(crate) fn apply_update(&mut self) {
        let Some(path) = self.upd.installer.clone() else {
            return;
        };
        if std::process::Command::new(path)
            .args(["/S", "--wait-for", &std::process::id().to_string()])
            .spawn()
            .is_ok()
        {
            let _ = self.proxy.send_event(Ev::Quit);
        }
    }

    /// The tray shows a waiting update at the top of its menu and in its tooltip.
    pub(crate) fn refresh_tray_update(&mut self) {
        use orbit_core::i18n::tr;
        let lang = self.ui_lang;
        let _ = self.tray_menu.remove(&self.tray_update);
        let mut tip = "Orbit".to_string();
        if let Some(r) = self.upd.available.clone() {
            let v = [("version", r.version.as_str())];
            let (text, enabled) = match self.upd.state {
                UpdateState::Ready => {
                    tip = tr(lang, "Orbit: update {version} is ready to install", &v);
                    (tr(lang, "Restart to install Orbit {version}", &v), true)
                }
                UpdateState::Downloading => (tr(lang, "Downloading Orbit {version}...", &v), false),
                UpdateState::Available => {
                    (tr(lang, "Update available: {version} (download)", &v), true)
                }
                _ => return self.finish_tray_tip(&tip),
            };
            self.tray_update.set_text(text);
            self.tray_update.set_enabled(enabled);
            let _ = self.tray_menu.insert(&self.tray_update, 0);
        }
        self.finish_tray_tip(&tip);
    }

    fn finish_tray_tip(&mut self, tip: &str) {
        let _ = self.tray.set_tooltip(Some(tip));
    }
}

/// How this copy was installed: an AppImage sets APPIMAGE, the packages put the binary in /usr/bin and dpkg lists its files.
#[cfg(target_os = "linux")]
fn linux_package() -> Option<orbit_core::update::LinuxPackage> {
    use orbit_core::update::LinuxPackage;
    use std::path::Path;
    if std::env::var_os("APPIMAGE").is_some() {
        return Some(LinuxPackage::AppImage);
    }
    if std::env::current_exe().ok()? != Path::new("/usr/bin/orbit-rs") {
        return None; // the .tar.gz or a build: the release page
    }
    Some(if Path::new("/var/lib/dpkg/info/orbit-rs.list").exists() {
        LinuxPackage::Deb
    } else {
        LinuxPackage::Rpm
    })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
