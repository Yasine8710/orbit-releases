//! Settings and key files. Orbit-RS writes to `%APPDATA%\orbit-rs`; until sign-off it reads Orbit's `%APPDATA%\orbit` as a fallback.
//! A portable copy keeps everything in `data` next to the executable and reads neither of those folders.
use crate::sys::secrets::Secrets;
use orbit_core::history::{
    delete_entry, parse_history, prune_old, push_entry, HistoryEntry, HISTORY_DAYS, MAX_ENTRIES,
};
use orbit_core::settings::{migrate_settings, Settings};
use serde_json::Value;
use std::path::PathBuf;

pub struct Store {
    pub dir: PathBuf,
    /// Orbit's folder (read only); None in a portable copy.
    pub orbit_dir: Option<PathBuf>,
}

fn read_json(p: &std::path::Path) -> Option<Value> {
    let b = std::fs::read(p).ok()?;
    serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok()
}

impl Store {
    pub fn new() -> Store {
        let roaming = crate::sys::paths::roaming();
        let portable = crate::sys::paths::portable_data();
        let orbit_dir = portable.is_none().then(|| roaming.join("orbit"));
        let dir = std::env::var_os("ORBIT_RS_DATA")
            .map(PathBuf::from)
            .or(portable)
            .unwrap_or_else(|| roaming.join("orbit-rs"));
        Store { dir, orbit_dir }
    }

    pub fn load_settings(&self) -> Settings {
        let file = read_json(&self.dir.join("settings.json"))
            .or_else(|| read_json(&self.orbit_dir.as_ref()?.join("settings.json")));
        migrate_settings(&file.unwrap_or(Value::Null))
    }

    /// Used by the Settings window in Phase 2.
    #[allow(dead_code)]
    pub fn save_settings(&self, s: &Settings) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        std::fs::write(
            self.dir.join("settings.json"),
            serde_json::to_vec_pretty(s).unwrap(),
        )
    }

    pub fn secrets(&self) -> Secrets {
        Secrets {
            dir: self.dir.clone(),
            orbit_dir: self.orbit_dir.clone().filter(|d| d.is_dir()),
        }
    }

    /// The key for a provider: environment variables (dev only, never stored), then the stored key.
    pub fn key(&self, provider: &str) -> Option<String> {
        let env = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
        env("ORBIT_API_KEY")
            .or_else(|| env(&format!("{}_API_KEY", provider.to_uppercase())))
            .or_else(|| self.secrets().get(provider))
    }

    // ---- history: opt-in, plain JSON, local only; never logged or sent anywhere ----

    fn history_file(&self) -> PathBuf {
        self.dir.join("history.json")
    }

    fn history_write(&self, list: &[HistoryEntry]) -> bool {
        std::fs::create_dir_all(&self.dir).is_ok()
            && std::fs::write(self.history_file(), serde_json::to_vec(list).unwrap()).is_ok()
    }

    /// Entries older than 7 days are deleted from disk whenever the log is touched, whether or not history is still on.
    pub fn history_list(&self) -> Vec<HistoryEntry> {
        let all = read_json(&self.history_file())
            .map(|v| parse_history(&v))
            .unwrap_or_default();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        match prune_old(&all, now, HISTORY_DAYS) {
            Some(kept) => {
                self.history_write(&kept);
                kept
            }
            None => all,
        }
    }

    pub fn history_add(&self, entry: HistoryEntry) {
        let _ = self.history_write(&push_entry(&self.history_list(), entry, MAX_ENTRIES));
        // best-effort; never block the action
    }

    /// False when no entry has this timestamp or the write failed.
    pub fn history_remove(&self, at: i64) -> bool {
        match delete_entry(&self.history_list(), at) {
            Some(next) => self.history_write(&next),
            None => false,
        }
    }

    pub fn history_clear(&self) {
        let _ = std::fs::remove_file(self.history_file());
    }

    // ---- markers: first-run and tutorial. Orbit's own markers count too, so the tour does not replay after migration ----

    pub fn marker_seen(&self, name: &str) -> bool {
        self.dir.join(name).exists()
            || self
                .orbit_dir
                .as_ref()
                .is_some_and(|d| d.join(name).exists())
    }

    pub fn write_marker(&self, name: &str) {
        // If this fails the tour or notice simply shows again next launch.
        if std::fs::create_dir_all(&self.dir).is_ok() {
            let _ = std::fs::write(self.dir.join(name), "seen");
        }
    }

    // ---- hosts the user allowed text to go to (#125): a JSON array of `host[:port]` ----

    fn approved_hosts(&self) -> Vec<String> {
        read_json(&self.dir.join("approved-destinations.json"))
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }

    pub fn destination_approved(&self, host: &str) -> bool {
        self.approved_hosts().iter().any(|h| h == host)
    }

    pub fn approve_destination(&self, host: &str) {
        let mut hosts = self.approved_hosts();
        if hosts.iter().any(|h| h == host) {
            return;
        }
        hosts.push(host.to_string());
        // If this fails Orbit asks again next time, which is the safe side.
        if std::fs::create_dir_all(&self.dir).is_ok() {
            let _ = std::fs::write(
                self.dir.join("approved-destinations.json"),
                serde_json::json!(hosts).to_string(),
            );
        }
    }

    // ---- update reminder: {version, at} when the user last answered "Later" ----

    pub fn last_reminder(&self) -> Option<(String, i64)> {
        let v = read_json(&self.dir.join("update-reminded"))?;
        Some((v["version"].as_str()?.to_string(), v["at"].as_i64()?))
    }

    pub fn remember_later(&self, version: &str, at: i64) {
        // Worst case the dialog shows again at the next launch.
        if std::fs::create_dir_all(&self.dir).is_ok() {
            let _ = std::fs::write(
                self.dir.join("update-reminded"),
                serde_json::json!({"version": version, "at": at}).to_string(),
            );
        }
    }
}
