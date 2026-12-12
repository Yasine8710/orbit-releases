//! Safe opening. Searching never runs anything; opening a result is an explicit action and is validated first:
//! the path must exist, lie inside an approved folder, and not pass through a link. Program and script types need
//! the user to confirm, because the Shell would run them.

use std::path::{Component, Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    /// The file is gone (moved or deleted since indexing).
    Missing,
    /// Not inside any approved folder, or tries to climb out with `..`.
    Outside,
    /// The path goes through a symbolic link or junction.
    Link,
    /// A UNC or device path: never opened from a search result.
    Remote,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    /// Canonical path to hand to the Shell.
    pub path: PathBuf,
    /// A program or script: ask the user before opening.
    pub needs_confirm: bool,
}

/// Extensions the Shell would execute (or hand to a script host) when "opened".
const RUNNABLE: &[&str] = &[
    "exe",
    "com",
    "scr",
    "msi",
    "msp",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "jar",
    "reg",
    "lnk",
    "url",
    "dll",
    "cpl",
    "msc",
    "appx",
    "msix",
    "appref-ms",
    "gadget",
    "py",
    "pyw",
    "pif",
    "application",
    "settingcontent-ms",
    "chm",
];

pub fn is_runnable(ext: &str) -> bool {
    RUNNABLE.contains(&ext.to_lowercase().as_str())
}

fn plain(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => p.to_path_buf(),
    }
}

/// Validate a path from a search result before any Shell call. `roots` are the approved folders.
pub fn validate(path: &Path, roots: &[PathBuf]) -> Result<Plan, OpenError> {
    let s = path.to_string_lossy();
    if (s.starts_with(r"\\") || s.starts_with("//")) && !roots.iter().any(|r| path.starts_with(r)) {
        return Err(OpenError::Remote);
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(OpenError::Outside);
    }
    let meta =
        std::fs::symlink_metadata(crate::discovery::long(path)).map_err(|_| OpenError::Missing)?;
    if meta.file_type().is_symlink() {
        return Err(OpenError::Link);
    }
    let canon = plain(
        &std::fs::canonicalize(crate::discovery::long(path)).map_err(|_| OpenError::Missing)?,
    );
    let root = roots
        .iter()
        .filter_map(|r| std::fs::canonicalize(crate::discovery::long(r)).ok())
        .map(|r| plain(&r))
        .find(|r| canon.starts_with(r))
        .ok_or(OpenError::Outside)?;
    // Every folder between the root and the file must be a real folder, not a link that leads elsewhere.
    let mut cur = canon.clone();
    while cur != root {
        if std::fs::symlink_metadata(crate::discovery::long(&cur))
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(true)
        {
            return Err(OpenError::Link);
        }
        if !cur.pop() {
            break;
        }
    }
    // The canonical path of a link differs from the one given; refuse if the file itself resolved elsewhere.
    if !same_path(&canon, &plain(path))
        && std::fs::symlink_metadata(crate::discovery::long(path))
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    {
        return Err(OpenError::Link);
    }
    let ext = canon
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    Ok(Plan {
        needs_confirm: is_runnable(&ext),
        path: canon,
    })
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::Builder::new()
            .tempdir_in(env!("CARGO_MANIFEST_DIR"))
            .unwrap();
        let root = fs::canonicalize(d.path()).unwrap();
        (d, plain(&root))
    }

    #[test]
    fn a_normal_document_inside_a_root_opens_without_confirmation() {
        let (_d, root) = setup();
        fs::write(root.join("report.pdf"), "x").unwrap();
        let p = validate(&root.join("report.pdf"), std::slice::from_ref(&root)).unwrap();
        assert!(!p.needs_confirm);
        assert!(p.path.ends_with("report.pdf"));
    }

    #[test]
    fn programs_and_scripts_need_confirmation() {
        let (_d, root) = setup();
        for name in [
            "setup.exe",
            "run.BAT",
            "x.ps1",
            "a.js",
            "b.vbs",
            "c.lnk",
            "d.msi",
            "e.py",
            "f.hta",
            "g.jar",
            "h.reg",
        ] {
            fs::write(root.join(name), "x").unwrap();
            assert!(
                validate(&root.join(name), std::slice::from_ref(&root))
                    .unwrap()
                    .needs_confirm,
                "{name}"
            );
        }
        fs::write(root.join("note.txt"), "x").unwrap();
        assert!(
            !validate(&root.join("note.txt"), std::slice::from_ref(&root))
                .unwrap()
                .needs_confirm
        );
    }

    #[test]
    fn a_vanished_file_is_missing() {
        let (_d, root) = setup();
        assert_eq!(
            validate(&root.join("gone.pdf"), std::slice::from_ref(&root)),
            Err(OpenError::Missing)
        );
    }

    #[test]
    fn paths_outside_every_root_or_climbing_out_are_refused() {
        let (_d, root) = setup();
        let (_o, other) = setup();
        fs::write(other.join("secret.txt"), "x").unwrap();
        assert_eq!(
            validate(&other.join("secret.txt"), std::slice::from_ref(&root)),
            Err(OpenError::Outside)
        );
        fs::create_dir_all(root.join("sub")).unwrap();
        let sneaky = root
            .join("sub")
            .join("..")
            .join("..")
            .join(other.file_name().unwrap())
            .join("secret.txt");
        assert_eq!(
            validate(&sneaky, std::slice::from_ref(&root)),
            Err(OpenError::Outside)
        );
        assert_eq!(
            validate(
                Path::new("C:\\Windows\\System32\\notepad.exe"),
                std::slice::from_ref(&root)
            ),
            Err(OpenError::Outside)
        );
    }

    #[test]
    fn a_sibling_folder_with_the_same_prefix_is_not_inside() {
        let (_d, root) = setup();
        let evil = PathBuf::from(format!("{}-evil", root.display()));
        fs::create_dir_all(&evil).unwrap();
        fs::write(evil.join("a.txt"), "x").unwrap();
        assert_eq!(
            validate(&evil.join("a.txt"), std::slice::from_ref(&root)),
            Err(OpenError::Outside)
        );
        let _ = fs::remove_dir_all(&evil);
    }

    #[test]
    fn unc_and_device_paths_are_refused() {
        let (_d, root) = setup();
        assert_eq!(
            validate(
                Path::new(r"\\server\share\file.txt"),
                std::slice::from_ref(&root)
            ),
            Err(OpenError::Remote)
        );
        assert_eq!(
            validate(Path::new(r"//server/share/file.txt"), &[root]),
            Err(OpenError::Remote)
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_to_the_outside_is_refused() {
        let (_d, root) = setup();
        let (_o, other) = setup();
        fs::write(other.join("secret.txt"), "x").unwrap();
        let link = root.join("link");
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&other)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !ok {
            eprintln!("junction could not be created; test skipped");
            return;
        }
        let r = validate(&link.join("secret.txt"), std::slice::from_ref(&root));
        assert!(
            matches!(r, Err(OpenError::Link) | Err(OpenError::Outside)),
            "{r:?}"
        );
    }

    #[test]
    fn long_paths_and_unicode_names_validate() {
        let (_d, root) = setup();
        let dir = root.join("مستندات");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("تقرير.pdf"), "x").unwrap();
        assert!(validate(&dir.join("تقرير.pdf"), std::slice::from_ref(&root)).is_ok());
    }

    #[test]
    fn folders_inside_a_root_validate_for_open_folder() {
        let (_d, root) = setup();
        fs::create_dir_all(root.join("project")).unwrap();
        let p = validate(&root.join("project"), std::slice::from_ref(&root)).unwrap();
        assert!(!p.needs_confirm);
    }
}
