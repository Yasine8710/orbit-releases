//! API keys. Built in #29 (Secret Service: GNOME Keyring, KWallet). Until then no key is stored or read.
use std::path::PathBuf;

pub struct Secrets {
    /// Orbit-RS data folder.
    pub dir: PathBuf,
    /// Orbit's data folder (read only), if present.
    pub orbit_dir: Option<PathBuf>,
}

impl Secrets {
    pub fn get(&self, _provider: &str) -> Option<String> {
        None
    }

    pub fn has(&self, _provider: &str) -> bool {
        false
    }

    pub fn set(&self, _provider: &str, _key: &str) -> Result<(), String> {
        Err("Saving keys is not available on Linux yet.".into())
    }

    pub fn clear(&self, _provider: &str) {}
}
