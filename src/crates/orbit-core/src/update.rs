//! Pure parts of the update check. Ported from `update-core.ts`, adapted to this build's own release tags
//! (`rs-v<version>`), so the Electron Orbit's updater never sees them and this one never sees Orbit's `v<version>`.
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

/// The public repository: source and installers.
pub const REPO: &str = "https://github.com/Yasine8710/orbit/";
pub const API: &str = "https://api.github.com/repos/Yasine8710/orbit/releases?per_page=20";
pub const TAG_PREFIX: &str = "rs-v";
/// How long after "Later" the restart dialog stays quiet; the tray item and tooltip still show a ready update.
pub const REMIND_EVERY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// "0.1.0", no prefix.
    pub version: String,
    /// Release page on GitHub.
    pub page: String,
    /// Direct installer link, or the release page when no installer is attached.
    pub download: String,
    /// Lower-case hex SHA-256 of the installer, when GitHub published one.
    pub sha256: Option<String>,
    /// Download links of every file of the release, all inside the repo.
    pub files: Vec<String>,
}

/// How Orbit was installed on Linux, so an update notice can link the file that updates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxPackage {
    Deb,
    Rpm,
    AppImage,
}

impl LinuxPackage {
    /// The file name `scripts/linux-package.sh` gives this package. `arch` is Rust's name (`x86_64`, `aarch64`).
    pub fn file(self, version: &str, arch: &str) -> String {
        match self {
            LinuxPackage::Deb => {
                let deb = match arch {
                    "x86_64" => "amd64",
                    "aarch64" => "arm64",
                    a => a,
                };
                format!("orbit-rs_{version}_{deb}.deb")
            }
            LinuxPackage::Rpm => format!("orbit-rs-{version}-1.{arch}.rpm"),
            LinuxPackage::AppImage => format!("Orbit-{version}-{arch}.AppImage"),
        }
    }
}

/// The link to this package's file in the release, or the release page when the release does not carry it.
pub fn linux_download(r: &Release, package: Option<LinuxPackage>) -> String {
    package
        .map(|p| format!("/{}", p.file(&r.version, std::env::consts::ARCH)))
        .and_then(|end| r.files.iter().find(|u| u.ends_with(&end)))
        .unwrap_or(&r.page)
        .clone()
}

fn version_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^v?(\d+)\.(\d+)\.(\d+)$").unwrap())
}

fn parts(v: &str) -> Option<[u64; 3]> {
    let c = version_re().captures(v)?;
    Some([c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse().ok()?])
}

/// True when `latest` is a higher x.y.z than `current`. Numeric per part, so 0.0.10 is newer than 0.0.9.
pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parts(current), parts(latest)) {
        (Some(a), Some(b)) => b > a,
        _ => false,
    }
}

/// One release of GitHub's list. Anything unexpected, a draft, a tag of another product or a link outside the repo gives None.
pub fn parse_release(o: &Value) -> Option<Release> {
    if o["draft"] == Value::Bool(true) {
        return None;
    }
    let tag = o["tag_name"].as_str()?;
    let version = tag.strip_prefix(TAG_PREFIX)?;
    parts(version)?;
    let page = o["html_url"].as_str()?;
    if !page.starts_with(REPO) {
        return None;
    }
    let want = format!("Orbit-RS-Setup-{version}.exe");
    let inside = |a: &&Value| {
        a["browser_download_url"]
            .as_str()
            .is_some_and(|u| u.starts_with(&format!("{REPO}releases/download/")))
    };
    let assets = o["assets"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let asset = assets
        .iter()
        .filter(inside)
        .find(|a| a["name"] == want.as_str());
    let files = assets
        .iter()
        .filter(inside)
        .filter_map(|a| a["browser_download_url"].as_str().map(String::from))
        .collect();
    let sha256 = asset
        .and_then(|a| a["digest"].as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::to_lowercase)
        .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()));
    Some(Release {
        version: version.into(),
        page: page.into(),
        download: asset
            .and_then(|a| a["browser_download_url"].as_str())
            .unwrap_or(page)
            .into(),
        sha256,
        files,
    })
}

/// The newest release of this product in GitHub's list (prereleases count: this build's releases are published as such).
pub fn newest(list: &Value) -> Option<Release> {
    list.as_array()?
        .iter()
        .filter_map(parse_release)
        .max_by_key(|r| parts(&r.version))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateState {
    Checking,
    Current,
    Available,
    Downloading,
    Ready,
    Failed,
    Off,
}

impl UpdateState {
    pub fn as_str(self) -> &'static str {
        match self {
            UpdateState::Checking => "checking",
            UpdateState::Current => "current",
            UpdateState::Available => "available",
            UpdateState::Downloading => "downloading",
            UpdateState::Ready => "ready",
            UpdateState::Failed => "failed",
            UpdateState::Off => "off",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateEvent {
    Check,
    None,
    /// A newer release we can only point to.
    Notice,
    /// One the updater now downloads.
    Found,
    Downloaded,
    Error,
    Disabled,
}

/// What the update flow shows after an event. A downloaded update ("ready") survives later checks and errors;
/// only switching update checks off clears it.
pub fn next_state(state: UpdateState, event: UpdateEvent) -> UpdateState {
    use UpdateEvent as E;
    use UpdateState as S;
    if event == E::Disabled {
        return S::Off;
    }
    if state == S::Ready {
        return S::Ready;
    }
    if state == S::Downloading && event == E::Check {
        return S::Downloading;
    }
    match event {
        E::Check => S::Checking,
        E::None => S::Current,
        E::Notice => S::Available,
        E::Found => S::Downloading,
        E::Downloaded => S::Ready,
        _ => S::Failed,
    }
}

/// Whether to ask "restart now?" again: never twice within a day for the same version, always for a newer one.
pub fn should_remind(last: Option<(&str, i64)>, version: &str, now: i64) -> bool {
    match last {
        Some((v, at)) if v == version => now - at >= REMIND_EVERY_MS || now < at,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, draft: bool, digest: Option<&str>) -> Value {
        let v = tag.trim_start_matches("rs-v");
        let mut asset = json!({"name": format!("Orbit-RS-Setup-{v}.exe"), "browser_download_url": format!("{REPO}releases/download/{tag}/Orbit-RS-Setup-{v}.exe")});
        if let Some(d) = digest {
            asset["digest"] = json!(d);
        }
        json!({"tag_name": tag, "draft": draft, "prerelease": true, "html_url": format!("{REPO}releases/tag/{tag}"), "assets": [asset]})
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("0.0.9", "0.0.10"));
        assert!(is_newer("0.1.0", "0.2.0"));
        assert!(is_newer("0.9.9", "1.0.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(!is_newer("0.1.0", "junk"));
        assert!(!is_newer("junk", "0.1.0"));
        assert!(is_newer("0.1.0", "v0.1.1"));
    }

    #[test]
    fn only_this_products_tags_count() {
        assert!(parse_release(&release("rs-v0.1.0", false, None)).is_some());
        let orbit = json!({"tag_name": "v0.0.18", "draft": false, "html_url": format!("{REPO}releases/tag/v0.0.18"), "assets": []});
        assert!(
            parse_release(&orbit).is_none(),
            "the Electron Orbit's releases are not ours"
        );
        assert!(parse_release(&release("rs-v0.1.0", true, None)).is_none());
        assert!(parse_release(&release("rs-vnext", false, None)).is_none());
    }

    #[test]
    fn links_outside_the_repo_are_refused() {
        let mut r = release("rs-v0.1.0", false, None);
        r["html_url"] = json!("https://evil.example/releases/tag/rs-v0.1.0");
        assert!(parse_release(&r).is_none());
        let mut r = release("rs-v0.1.0", false, None);
        r["assets"][0]["browser_download_url"] =
            json!("https://evil.example/Orbit-RS-Setup-0.1.0.exe");
        let p = parse_release(&r).unwrap();
        assert_eq!(
            p.download, p.page,
            "an installer link outside the repo falls back to the page"
        );
    }

    #[test]
    fn the_digest_is_read_and_checked() {
        let h = "a".repeat(64);
        let p = parse_release(&release(
            "rs-v0.1.0",
            false,
            Some(&format!("sha256:{}", h.to_uppercase())),
        ))
        .unwrap();
        assert_eq!(p.sha256.as_deref(), Some(h.as_str()));
        assert!(
            parse_release(&release("rs-v0.1.0", false, Some("sha256:short")))
                .unwrap()
                .sha256
                .is_none()
        );
        assert!(parse_release(&release("rs-v0.1.0", false, Some("md5:abc")))
            .unwrap()
            .sha256
            .is_none());
        assert!(parse_release(&release("rs-v0.1.0", false, None))
            .unwrap()
            .sha256
            .is_none());
    }

    #[test]
    fn linux_links_the_file_it_was_installed_from() {
        let mut o = release("rs-v1.1.0", false, None);
        let arch = std::env::consts::ARCH;
        let deb = LinuxPackage::Deb.file("1.1.0", arch);
        let app = LinuxPackage::AppImage.file("1.1.0", arch);
        let rpm = LinuxPackage::Rpm.file("1.1.0", arch);
        for name in [&deb, &app] {
            let url = format!("{REPO}releases/download/rs-v1.1.0/{name}");
            o["assets"]
                .as_array_mut()
                .unwrap()
                .push(json!({"name": name, "browser_download_url": url}));
        }
        o["assets"].as_array_mut().unwrap().push(
            json!({"name": rpm, "browser_download_url": format!("https://evil.example/{rpm}")}),
        );
        let r = parse_release(&o).unwrap();
        assert!(linux_download(&r, Some(LinuxPackage::Deb)).ends_with(&format!("/rs-v1.1.0/{deb}")));
        assert!(linux_download(&r, Some(LinuxPackage::AppImage)).ends_with(&format!("/{app}")));
        assert_eq!(
            linux_download(&r, Some(LinuxPackage::Rpm)),
            r.page,
            "a link outside the repo is never offered"
        );
        assert_eq!(linux_download(&r, None), r.page);
    }

    #[test]
    fn linux_file_names_follow_the_arch() {
        assert_eq!(
            LinuxPackage::Deb.file("1.0.4", "x86_64"),
            "orbit-rs_1.0.4_amd64.deb"
        );
        assert_eq!(
            LinuxPackage::Deb.file("1.0.4", "aarch64"),
            "orbit-rs_1.0.4_arm64.deb"
        );
        assert_eq!(
            LinuxPackage::Rpm.file("1.0.4", "aarch64"),
            "orbit-rs-1.0.4-1.aarch64.rpm"
        );
        assert_eq!(
            LinuxPackage::AppImage.file("1.0.4", "aarch64"),
            "Orbit-1.0.4-aarch64.AppImage"
        );
    }

    #[test]
    fn the_newest_release_wins() {
        let list = json!([
            release("rs-v0.1.9", false, None),
            release("rs-v0.1.10", false, None),
            release("rs-v0.1.2", false, None)
        ]);
        assert_eq!(newest(&list).unwrap().version, "0.1.10");
        assert!(newest(&json!([])).is_none());
        assert!(newest(&json!("x")).is_none());
    }

    #[test]
    fn the_state_machine_keeps_a_ready_update() {
        use UpdateEvent as E;
        use UpdateState as S;
        assert_eq!(next_state(S::Checking, E::None), S::Current);
        assert_eq!(next_state(S::Current, E::Found), S::Downloading);
        assert_eq!(next_state(S::Downloading, E::Check), S::Downloading);
        assert_eq!(next_state(S::Downloading, E::Downloaded), S::Ready);
        assert_eq!(next_state(S::Ready, E::Error), S::Ready);
        assert_eq!(next_state(S::Ready, E::None), S::Ready);
        assert_eq!(next_state(S::Ready, E::Disabled), S::Off);
        assert_eq!(next_state(S::Current, E::Error), S::Failed);
        assert_eq!(next_state(S::Current, E::Notice), S::Available);
        assert_eq!(S::Ready.as_str(), "ready");
    }

    #[test]
    fn the_restart_dialog_is_quiet_for_a_day() {
        let day = REMIND_EVERY_MS;
        assert!(should_remind(None, "0.1.0", 0));
        assert!(!should_remind(
            Some(("0.1.0", 1000)),
            "0.1.0",
            1000 + day - 1
        ));
        assert!(should_remind(Some(("0.1.0", 1000)), "0.1.0", 1000 + day));
        assert!(
            should_remind(Some(("0.1.0", 1000)), "0.1.1", 1001),
            "a newer version always asks"
        );
        assert!(
            should_remind(Some(("0.1.0", 5000)), "0.1.0", 10),
            "a clock that went backwards asks again"
        );
    }
}
