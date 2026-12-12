//! Phase 0 spike: proves the Windows APIs Orbit reaches through PowerShell today.
use std::time::Instant;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
};

const ENTROPY: &[u8] = b"orbit-rs/secrets/v1";

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr() as *mut u8,
    }
}

fn dpapi() -> windows::core::Result<()> {
    let secret = b"sk-test-0123456789";
    let ent = blob(ENTROPY);
    let input = blob(secret);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: blobs point at live slices; out is freed with LocalFree below.
    unsafe {
        CryptProtectData(&input, w!("orbit"), Some(&ent), None, None, 0, &mut out)?;
        let cipher = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        windows::Win32::Foundation::LocalFree(Some(HLOCAL(out.pbData as _)));
        let cin = blob(&cipher);
        let mut plain = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&cin, None, Some(&ent), None, None, 0, &mut plain)?;
        let got = std::slice::from_raw_parts(plain.pbData, plain.cbData as usize).to_vec();
        windows::Win32::Foundation::LocalFree(Some(HLOCAL(plain.pbData as _)));
        assert_eq!(got, secret);
        println!("dpapi: ok, cipher {} bytes, round trip equal", cipher.len());
    }
    Ok(())
}

type Snapshot = Vec<(u32, Vec<u8>)>;

fn clip_snapshot() -> windows::core::Result<Snapshot> {
    let mut snap = Vec::new();
    // SAFETY: clipboard is opened for the duration; HGLOBAL data is locked while copied.
    unsafe {
        OpenClipboard(None)?;
        let mut fmt = 0;
        loop {
            fmt = EnumClipboardFormats(fmt);
            if fmt == 0 {
                break;
            }
            // GDI handle formats (bitmap, palette, metafile) are not HGLOBAL; skip them in the spike.
            if matches!(fmt, 2 | 3 | 9 | 14 | 0x0082 | 0x0083 | 0x008E) {
                continue;
            }
            if let Ok(h) = GetClipboardData(fmt) {
                let g = HGLOBAL(h.0);
                let p = GlobalLock(g);
                if !p.is_null() {
                    let n = GlobalSize(g);
                    snap.push((fmt, std::slice::from_raw_parts(p as *const u8, n).to_vec()));
                    let _ = GlobalUnlock(g);
                }
            }
        }
        CloseClipboard()?;
    }
    Ok(snap)
}

fn clip_set(items: &[(u32, Vec<u8>)]) -> windows::core::Result<()> {
    // SAFETY: each allocation is handed to the clipboard, which then owns it.
    unsafe {
        OpenClipboard(None)?;
        EmptyClipboard()?;
        for (fmt, data) in items {
            let g = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
            let p = GlobalLock(g) as *mut u8;
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(g);
            SetClipboardData(*fmt, Some(HANDLE(g.0)))?;
        }
        CloseClipboard()?;
    }
    Ok(())
}

fn clip() -> windows::core::Result<()> {
    let before: Vec<u16> = "orbit clip test \u{0645}\u{0631}\u{062d}\u{0628}\u{0627}\0"
        .encode_utf16()
        .collect();
    let bytes: Vec<u8> = before.iter().flat_map(|u| u.to_le_bytes()).collect();
    clip_set(&[(13, bytes.clone())])?; // CF_UNICODETEXT
    let t = Instant::now();
    let snap = clip_snapshot()?;
    clip_set(&[(13, b"\x41\0\0\0".to_vec())])?; // something else
    clip_set(&snap)?;
    let after = clip_snapshot()?;
    println!(
        "clip: snapshot+restore {:?}, formats {}, equal {}",
        t.elapsed(),
        after.len(),
        snap == after
    );
    assert_eq!(snap, after);
    Ok(())
}

fn uia() -> windows::core::Result<()> {
    // SAFETY: standard COM init on this thread; UIA objects are released on drop.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let t = Instant::now();
        let auto: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        println!("uia: engine created in {:?}", t.elapsed());
        println!("uia: focus a window with selected text; reading in 4 s");
        std::thread::sleep(std::time::Duration::from_secs(4));
        let t = Instant::now();
        let el = auto.GetFocusedElement()?;
        let pat = el.GetCurrentPattern(UIA_TextPatternId)?;
        let tp: IUIAutomationTextPattern = pat.cast()?;
        let sel = tp.GetSelection()?;
        let mut out = String::new();
        for i in 0..sel.Length()? {
            out.push_str(&sel.GetElement(i)?.GetText(10_000)?.to_string());
        }
        println!("uia: {} chars in {:?}", out.chars().count(), t.elapsed());
        println!("uia: text = {out:?}");
    }
    Ok(())
}

fn ocr(path: &str) -> windows::core::Result<()> {
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::{FileAccessMode, StorageFile};
    let t = Instant::now();
    let file = StorageFile::GetFileFromPathAsync(&windows::core::HSTRING::from(path))?.join()?;
    let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
    let bmp = BitmapDecoder::CreateAsync(&stream)?
        .join()?
        .GetSoftwareBitmapAsync()?
        .join()?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let res = engine.RecognizeAsync(&bmp)?.join()?;
    println!("ocr: {:?} in {:?}", res.Text()?.to_string(), t.elapsed());
    Ok(())
}

/// Reads Orbit's Electron safeStorage secrets: DPAPI-protected AES key in Local State, v10 + nonce + AES-256-GCM.
/// Prints only lengths, never key material.
fn import_secrets() {
    use aes_gcm::{
        aead::{Aead, KeyInit},
        Aes256Gcm, Nonce,
    };
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    let dir = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("orbit");
    let ls: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("Local State")).unwrap()).unwrap();
    let wrapped = B64
        .decode(ls["os_crypt"]["encrypted_key"].as_str().unwrap())
        .unwrap();
    assert_eq!(&wrapped[..5], b"DPAPI");
    let cin = blob(&wrapped[5..]);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: cin points at a live slice; out is freed with LocalFree.
    let key = unsafe {
        CryptUnprotectData(&cin, None, None, None, None, 0, &mut out).expect("dpapi unwrap");
        let k = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        windows::Win32::Foundation::LocalFree(Some(HLOCAL(out.pbData as _)));
        k
    };
    println!("secrets: AES key unwrapped, {} bytes", key.len());
    let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
    let sec: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("secrets.json")).unwrap()).unwrap();
    for (name, v) in sec.as_object().unwrap() {
        let b = B64.decode(v.as_str().unwrap()).unwrap();
        let ok = &b[..3] == b"v10"
            && cipher
                .decrypt(Nonce::from_slice(&b[3..15]), &b[15..])
                .map(|p| println!("secrets: {name} decrypted, {} chars", p.len()))
                .is_ok();
        if !ok {
            println!("secrets: {name} FAILED");
        }
    }
}

fn main() -> windows::core::Result<()> {
    let _ = PCWSTR::null();
    match std::env::args().nth(1).as_deref() {
        Some("dpapi") => dpapi(),
        Some("clip") => clip(),
        Some("uia") => uia(),
        Some("secrets") => {
            import_secrets();
            Ok(())
        }
        Some("ocr") => ocr(&std::env::args().nth(2).unwrap_or_default()),
        _ => {
            println!("usage: win-probe dpapi|clip|uia");
            Ok(())
        }
    }
}
