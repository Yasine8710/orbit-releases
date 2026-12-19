//! Start with Windows: one value under the current user's Run key. Nothing is written without the user turning it on.
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_SZ,
};

const NAME: PCWSTR = w!("Orbit");

/// Registers or removes the Run entry for this executable. Returns false if the registry refused.
pub fn set(enabled: bool) -> bool {
    if crate::paths::packaged() {
        // A package's registry writes stay private to it, so Windows would never read a Run value: use the manifest's startup task.
        std::thread::spawn(move || {
            let _ = set_startup_task(enabled);
        });
        return true;
    }
    let mut key = HKEY::default();
    // SAFETY: opens the per-user Run key for writing; the handle is closed before returning.
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            Some(0),
            KEY_SET_VALUE,
            &mut key,
        )
        .is_err()
        {
            return false;
        }
        let ok = if enabled {
            let Ok(exe) = std::env::current_exe() else {
                let _ = RegCloseKey(key);
                return false;
            };
            let quoted = format!("\"{}\"", exe.display());
            let wide: Vec<u8> = quoted
                .encode_utf16()
                .chain(std::iter::once(0))
                .flat_map(u16::to_le_bytes)
                .collect();
            RegSetValueExW(key, NAME, None, REG_SZ, Some(&wide)).is_ok()
        } else {
            // Removing a value that is not there is fine.
            let _ = RegDeleteValueW(key, NAME);
            true
        };
        let _ = RegCloseKey(key);
        ok
    }
}

/// A development build must never register itself: it would point at a throwaway target folder. A portable copy leaves
/// the registry alone, also because the value may belong to an installed Orbit.
pub fn is_installed_build() -> bool {
    crate::paths::portable_data().is_none()
        && std::env::current_exe()
            .map(|p| !p.components().any(|c| c.as_os_str() == "target"))
            .unwrap_or(false)
}

/// The `OrbitStartup` task declared in the Store package manifest (scripts/msix.py). A user who turned it off in Task
/// Manager stays off: Windows then ignores the request.
fn set_startup_task(enabled: bool) -> windows::core::Result<()> {
    use windows::ApplicationModel::StartupTask;
    let task = StartupTask::GetAsync(&windows::core::HSTRING::from("OrbitStartup"))?.join()?;
    if enabled {
        task.RequestEnableAsync()?.join()?;
    } else {
        task.Disable()?;
    }
    Ok(())
}
