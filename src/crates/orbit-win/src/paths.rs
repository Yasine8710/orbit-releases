//! Known folders.
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// Ships in the portable zip next to `orbit.exe`; its presence makes the build portable.
const PORTABLE_MARKER: &str = "portable.txt";

/// The data folder of a portable copy (`data` next to the executable), or None for an installed or development build.
pub fn portable_data() -> Option<PathBuf> {
    portable_data_in(std::env::current_exe().ok()?.parent()?)
}

fn portable_data_in(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir
        .join(PORTABLE_MARKER)
        .is_file()
        .then(|| exe_dir.join("data"))
}

/// True when Orbit runs from its Microsoft Store (MSIX) package: the Store then updates it and owns start-with-Windows.
pub fn packaged() -> bool {
    let mut len = 0u32;
    // SAFETY: a zero length with no buffer only asks whether a package identity exists; nothing is written.
    let r = unsafe {
        windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName(&mut len, None)
    };
    r != windows::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE
}

/// The user's Pictures folder (it may have been moved by the user).
pub fn pictures() -> Option<PathBuf> {
    // SAFETY: the returned string is copied out and then freed with CoTaskMemFree, as the API requires.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Base folder for settings and keys: `%APPDATA%`.
pub fn roaming() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
}

/// Base folder for the web view's own data: `%LOCALAPPDATA%`.
pub fn local() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_folder_with_the_marker_is_portable() {
        let dir = std::env::temp_dir().join(format!("orbit-portable-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(portable_data_in(&dir), None);
        std::fs::write(dir.join(PORTABLE_MARKER), "").unwrap();
        assert_eq!(portable_data_in(&dir), Some(dir.join("data")));
        let _ = std::fs::remove_dir_all(dir);
    }
}
