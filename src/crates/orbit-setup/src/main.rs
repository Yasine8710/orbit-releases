//! Per-user installer and uninstaller for Orbit. No admin, no external tools.
//!
//! `Orbit-RS-Setup.exe`            install (shows nothing but an error box if it fails), then start Orbit
//! `Orbit-RS-Setup.exe /S`         silent install (what the updater runs)
//! `--wait-for <pid>`              wait for that process to exit first (the running Orbit that started the update)
//! `--norun`                       do not start Orbit afterwards
//! `uninstall.exe --uninstall`     remove Orbit; the user's settings and keys stay
#![windows_subsystem = "windows"]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

const APP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/orbit.exe"));
const VERSION: &str = env!("CARGO_PKG_VERSION");
const NAME: &str = "Orbit";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\OrbitRS");
const WEBVIEW_BOOTSTRAPPER: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn error_box(message: &str) {
    let (m, t) = (wide(message), wide("Orbit setup"));
    // SAFETY: both buffers are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(m.as_ptr()),
            PCWSTR(t.as_ptr()),
            MB_OK | MB_ICONERROR,
        )
    };
}

fn install_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("Programs")
        .join("Orbit RS")
}

fn restore_shortcut_path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("Microsoft/Windows/Start Menu/Programs/Orbit - restore taskbar.lnk")
}

fn shortcut_path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("Microsoft/Windows/Start Menu/Programs/Orbit.lnk")
}

/// Waits (up to `max`) for a process to exit, so its executable can be replaced.
fn wait_for(pid: u32, max: Duration) {
    // SAFETY: opens a synchronize-only handle and closes it.
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, max.as_millis() as u32);
            let _ = CloseHandle(h);
        }
    }
}

/// Is the WebView2 runtime installed (machine-wide or for this user)?
fn webview2_present() -> bool {
    let client =
        w!("SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}");
    let wow = w!("SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}");
    let has = |root: HKEY, sub: PCWSTR| -> bool {
        let mut k = HKEY::default();
        // SAFETY: opens and closes a registry key.
        unsafe {
            if RegOpenKeyExW(root, sub, Some(0), KEY_READ, &mut k).is_err() {
                return false;
            }
            let mut len = 0u32;
            let ok =
                RegQueryValueExW(k, w!("pv"), None, None, None, Some(&mut len)).is_ok() && len > 2;
            let _ = RegCloseKey(k);
            ok
        }
    };
    has(HKEY_LOCAL_MACHINE, wow)
        || has(HKEY_LOCAL_MACHINE, client)
        || has(HKEY_CURRENT_USER, client)
}

/// Installs Microsoft's evergreen WebView2 runtime when it is missing (Windows 11 and most Windows 10 already have it).
fn ensure_webview2() -> Result<(), String> {
    if webview2_present() {
        return Ok(());
    }
    let tmp = std::env::temp_dir().join("MicrosoftEdgeWebview2Setup.exe");
    let (u, f) = (wide(WEBVIEW_BOOTSTRAPPER), wide(&tmp.to_string_lossy()));
    // SAFETY: both buffers are NUL-terminated and outlive the call.
    unsafe { windows::Win32::System::Com::Urlmon::URLDownloadToFileW(None, PCWSTR(u.as_ptr()), PCWSTR(f.as_ptr()), 0, None) }.map_err(|_| "Could not download the Microsoft WebView2 runtime that Orbit needs. Check your connection and run setup again.")?;
    let status = std::process::Command::new(&tmp)
        .args(["/silent", "/install"])
        .status()
        .map_err(|_| "Could not run the WebView2 setup.")?;
    let _ = std::fs::remove_file(&tmp);
    if status.success() && webview2_present() {
        Ok(())
    } else {
        Err("The WebView2 runtime did not install.".into())
    }
}

fn set_string(k: HKEY, name: PCWSTR, value: &str) {
    let bytes: Vec<u8> = wide(value).into_iter().flat_map(u16::to_le_bytes).collect();
    // SAFETY: writes a string value into an open key.
    unsafe {
        let _ = RegSetValueExW(k, name, None, REG_SZ, Some(&bytes));
    }
}

fn set_dword(k: HKEY, name: PCWSTR, value: u32) {
    // SAFETY: writes a DWORD value into an open key.
    unsafe {
        let _ = RegSetValueExW(k, name, None, REG_DWORD, Some(&value.to_le_bytes()));
    }
}

fn register_uninstall(dir: &Path, size_kb: u32) {
    let mut k = HKEY::default();
    // SAFETY: creates and closes a per-user key.
    unsafe {
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            KEY,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut k,
            None,
        )
        .is_err()
        {
            return;
        }
    }
    set_string(k, w!("DisplayName"), "Orbit (Rust)");
    set_string(k, w!("DisplayVersion"), VERSION);
    set_string(k, w!("Publisher"), "Yasine8710");
    set_string(k, w!("InstallLocation"), &dir.to_string_lossy());
    set_string(
        k,
        w!("DisplayIcon"),
        &dir.join("orbit.exe").to_string_lossy(),
    );
    set_string(
        k,
        w!("UninstallString"),
        &format!("\"{}\" --uninstall", dir.join("uninstall.exe").display()),
    );
    set_dword(k, w!("NoModify"), 1);
    set_dword(k, w!("NoRepair"), 1);
    set_dword(k, w!("EstimatedSize"), size_kb);
    // SAFETY: closes the key opened above.
    unsafe {
        let _ = RegCloseKey(k);
    }
}

fn make_shortcut(
    target: &Path,
    args: &str,
    description: &str,
    lnk: &Path,
) -> windows::core::Result<()> {
    // SAFETY: standard COM use on this thread; every interface is released on drop.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let t = wide(&target.to_string_lossy());
        link.SetPath(PCWSTR(t.as_ptr()))?;
        let d = wide(
            &target
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        link.SetWorkingDirectory(PCWSTR(d.as_ptr()))?;
        let a = wide(args);
        link.SetArguments(PCWSTR(a.as_ptr()))?;
        let desc = wide(description);
        link.SetDescription(PCWSTR(desc.as_ptr()))?;
        let file: IPersistFile = link.cast()?;
        if let Some(parent) = lnk.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let l = wide(&lnk.to_string_lossy());
        file.Save(PCWSTR(l.as_ptr()), true)
    }
}

/// Copies a file, retrying while it is still locked by the process that is shutting down.
fn copy_when_free(bytes: &[u8], to: &Path) -> Result<(), String> {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        match std::fs::write(to, bytes) {
            Ok(()) => return Ok(()),
            Err(e) if Instant::now() < until => {
                let _ = e;
                std::thread::sleep(Duration::from_millis(300));
            }
            Err(e) => return Err(format!("Could not write {}: {e}", to.display())),
        }
    }
}

fn install(run_after: bool) -> Result<(), String> {
    if APP.is_empty() {
        return Err("This setup was built without the app inside it.".into());
    }
    ensure_webview2()?;
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    copy_when_free(APP, &dir.join("orbit.exe"))?;
    // The uninstaller is this same program, kept next to the app.
    if let Ok(me) = std::env::current_exe() {
        if let Ok(bytes) = std::fs::read(me) {
            let _ = copy_when_free(&bytes, &dir.join("uninstall.exe"));
        }
    }
    let _ = make_shortcut(
        &dir.join("orbit.exe"),
        "",
        "Orbit: an AI helper at your cursor",
        &shortcut_path(),
    );
    // If the bar ever misbehaves: gives the Windows taskbar back and turns the bar off, without starting Orbit.
    let _ = make_shortcut(
        &dir.join("orbit.exe"),
        "--restore-taskbar --force",
        "Gives the Windows taskbar back and turns Orbit Bar off",
        &restore_shortcut_path(),
    );
    register_uninstall(&dir, (APP.len() / 1024 * 2) as u32);
    if run_after {
        let _ = std::process::Command::new(dir.join("orbit.exe"))
            .current_dir(&dir)
            .spawn();
    }
    Ok(())
}

fn uninstall() -> Result<(), String> {
    let dir = install_dir();
    // Stop a running Orbit from this folder first, so its file can be removed. Only that exact file: the Electron
    // Orbit is also called Orbit.exe and must never be touched.
    let exe = dir.join("orbit.exe");
    let script = format!("Get-Process orbit -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq '{}' }} | Stop-Process -Force", exe.display().to_string().replace('\'', "''"));
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = std::fs::remove_file(shortcut_path());
    let _ = std::fs::remove_file(restore_shortcut_path());
    // SAFETY: removes per-user registry entries this installer created.
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, KEY);
        let mut k = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            Some(0),
            KEY_SET_VALUE,
            &mut k,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(k, w!("Orbit"));
            let _ = RegCloseKey(k);
        }
    }
    let _ = std::fs::remove_file(dir.join("orbit.exe"));
    // This program is the uninstaller: a shell outlives it and removes the rest once this process has gone.
    let _ = std::process::Command::new("cmd")
        .raw_arg(format!(
            "/C ping -n 3 127.0.0.1 >nul & rmdir /S /Q \"{}\"",
            dir.display()
        ))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a.eq_ignore_ascii_case(f));
    if let Some(pid) = args
        .iter()
        .position(|a| a == "--wait-for")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse::<u32>().ok())
    {
        wait_for(pid, Duration::from_secs(20));
    }
    let r = if has("--uninstall") {
        uninstall()
    } else {
        install(!has("--norun"))
    };
    if let Err(e) = r {
        if !has("/S") {
            error_box(&format!(
                "{NAME} could not be {}: {e}",
                if has("--uninstall") {
                    "removed"
                } else {
                    "installed"
                }
            ));
        }
        std::process::exit(1);
    }
}
