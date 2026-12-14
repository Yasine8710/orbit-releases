//! API keys. Orbit-RS keeps its own file, encrypted per user with DPAPI. Keys saved by Orbit (Electron
//! `safeStorage`: a DPAPI-protected AES key in `Local State`, AES-256-GCM `v10` blobs) can be read, never written.
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use windows::core::w;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
};

const ENTROPY: &[u8] = b"orbit-rs/secrets/v1";

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr() as *mut u8,
    }
}

fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    // SAFETY: `out` was filled by DPAPI and is freed exactly once here.
    unsafe {
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        v
    }
}

pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    let (input, ent) = (blob(data), blob(ENTROPY));
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: blobs point at live slices for the duration of the call.
    unsafe { CryptProtectData(&input, w!("orbit-rs"), Some(&ent), None, None, 0, &mut out).ok()? };
    Some(take(out))
}

pub fn unprotect(data: &[u8], entropy: Option<&[u8]>) -> Option<Vec<u8>> {
    let input = blob(data);
    let ent = entropy.map(blob);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: blobs point at live slices for the duration of the call.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            ent.as_ref().map(|e| e as *const _),
            None,
            None,
            0,
            &mut out,
        )
        .ok()?
    };
    Some(take(out))
}

fn read_json(p: &Path) -> Map<String, Value> {
    std::fs::read(p)
        .ok()
        .and_then(|b| {
            serde_json::from_slice::<Value>(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok()
        })
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

pub struct Secrets {
    /// Orbit-RS data folder (read and write).
    pub dir: PathBuf,
    /// Orbit's data folder (read only), if present.
    pub orbit_dir: Option<PathBuf>,
}

impl Secrets {
    pub fn get(&self, provider: &str) -> Option<String> {
        if let Some(v) = read_json(&self.dir.join("secrets.json"))
            .get(provider)
            .and_then(Value::as_str)
        {
            let b = B64.decode(v).ok()?;
            return String::from_utf8(unprotect(&b, Some(ENTROPY))?).ok();
        }
        import_orbit(self.orbit_dir.as_deref()?, provider)
    }

    pub fn has(&self, provider: &str) -> bool {
        self.get(provider).is_some()
    }

    pub fn set(&self, provider: &str, key: &str) -> Result<(), String> {
        let enc = protect(key.as_bytes()).ok_or("Secure storage is unavailable on this system.")?;
        let p = self.dir.join("secrets.json");
        let mut m = read_json(&p);
        m.insert(provider.into(), Value::String(B64.encode(enc)));
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        std::fs::write(p, serde_json::to_vec_pretty(&m).unwrap()).map_err(|e| e.to_string())
    }

    pub fn clear(&self, provider: &str) {
        let p = self.dir.join("secrets.json");
        let mut m = read_json(&p);
        if m.remove(provider).is_some() {
            let _ = std::fs::write(p, serde_json::to_vec_pretty(&m).unwrap());
        }
    }
}

/// Reads a key saved by Orbit. Returns None on any mismatch; never writes anything.
pub fn import_orbit(dir: &Path, provider: &str) -> Option<String> {
    let ls = read_json(&dir.join("Local State"));
    let wrapped = B64
        .decode(ls.get("os_crypt")?.get("encrypted_key")?.as_str()?)
        .ok()?;
    let key = unprotect(wrapped.strip_prefix(b"DPAPI")?, None)?;
    let blob = B64
        .decode(
            read_json(&dir.join("secrets.json"))
                .get(provider)?
                .as_str()?,
        )
        .ok()?;
    let body = blob.strip_prefix(b"v10")?;
    if body.len() < 12 + 16 {
        return None;
    }
    let plain = Aes256Gcm::new_from_slice(&key)
        .ok()?
        .decrypt(Nonce::from_slice(&body[..12]), &body[12..])
        .ok()?;
    String::from_utf8(plain).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trip() {
        let c = protect(b"sk-test-123").unwrap();
        assert_ne!(c, b"sk-test-123");
        assert_eq!(unprotect(&c, Some(ENTROPY)).unwrap(), b"sk-test-123");
        assert!(unprotect(&c, None).is_none(), "wrong entropy must fail");
    }

    #[test]
    fn own_store_round_trip_and_clear() {
        let dir = std::env::temp_dir().join(format!("orbit-rs-test-{}", std::process::id()));
        let s = Secrets {
            dir: dir.clone(),
            orbit_dir: None,
        };
        assert!(s.get("gemini").is_none());
        s.set("gemini", "key-12345678").unwrap();
        assert_eq!(s.get("gemini").as_deref(), Some("key-12345678"));
        s.clear("gemini");
        assert!(!s.has("gemini"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
