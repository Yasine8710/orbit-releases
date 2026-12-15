//! API keys in the Secret Service (GNOME Keyring, KWallet): encrypted with the user's login, unlocked when they log in, the
//! same protection DPAPI gives on Windows. One item per provider (service `orbit-rs`, account = provider id).
//! Nothing is ever written in plain text: with no Secret Service running, saving fails and Settings shows why.
use keyring::Entry;
use std::path::PathBuf;

const SERVICE: &str = "orbit-rs";

pub struct Secrets {
    /// Orbit-RS data folder (kept for the same shape as Windows; keys are not stored there on Linux).
    pub dir: PathBuf,
    /// Orbit's data folder (read only), if present. Orbit 0.0.18 never ran on Linux, so there is nothing to import.
    pub orbit_dir: Option<PathBuf>,
}

impl Secrets {
    pub fn get(&self, provider: &str) -> Option<String> {
        let key = Entry::new(SERVICE, provider).ok()?.get_password().ok()?;
        (!key.is_empty()).then_some(key)
    }

    pub fn has(&self, provider: &str) -> bool {
        self.get(provider).is_some()
    }

    pub fn set(&self, provider: &str, key: &str) -> Result<(), String> {
        Entry::new(SERVICE, provider)
            .and_then(|e| e.set_password(key))
            .map_err(|e| match e {
                keyring::Error::PlatformFailure(_) | keyring::Error::NoStorageAccess(_) => {
                    "No keyring is running (GNOME Keyring or KWallet), so the key was not saved."
                        .to_string()
                }
                _ => "The keyring refused the key, so it was not saved.".to_string(),
            })
    }

    pub fn clear(&self, provider: &str) {
        if let Ok(e) = Entry::new(SERVICE, provider) {
            let _ = e.delete_credential();
        }
    }
}
