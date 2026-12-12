//! The search backend: Windows Search answers, Orbit stores nothing. A read query reaches the OS index (`SystemIndex`)
//! through ADODB in a hidden PowerShell, so there is no index, no model and no vector file of Orbit's own, and no
//! `unsafe` here. When the Windows Search service is off, a short name-only walk of the user's own folders answers instead.

use crate::discovery::Category;
use crate::fold::fold;
use crate::query::{civil_from_days, Kind, Query, Sort};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub path: String,
    pub name: String,
    pub parent: String,
    pub ext: String,
    pub category: &'static str,
    pub size: u64,
    pub modified: i64,
    pub is_dir: bool,
    /// The matching passage the OS kept, when the text of the file matched.
    pub snippet: Option<String>,
    /// Every word of the topic is in the file name (otherwise the match is in the text).
    pub name_match: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The Windows Search service did not answer: not running, or PowerShell is missing.
    Unavailable,
    Cancelled,
}

/// Rows asked of the index; sensitive folders are dropped after, so this is more than the list shows.
const ASK: usize = 200;
pub const SHOWN: usize = 50;

/// Folders whose files never appear in a result.
const SKIP: &[&str] = &[
    "\\appdata\\",
    "\\.ssh\\",
    "\\node_modules\\",
    "\\$recycle.bin\\",
    "\\.git\\",
];

/// Letters, digits and `-_.` only: a word that goes into a SQL string cannot carry a quote or a wildcard.
fn safe_words(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '.')))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn iso(secs: i64) -> String {
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        t / 3600,
        t % 3600 / 60,
        t % 60
    )
}

fn sql_str(s: &str) -> String {
    s.replace('\'', "''")
}

const CODE: &[&str] = &[
    "rs", "py", "js", "ts", "tsx", "jsx", "java", "kt", "c", "h", "cpp", "hpp", "cs", "go", "php",
    "rb", "swift", "dart", "sh", "ps1", "sql", "html", "css", "json", "toml", "yaml", "yml", "xml",
];
const ARCHIVE: &[&str] = &["zip", "rar", "7z", "tar", "gz", "bz2", "xz"];

/// The SQL for a reading of the user's words, or None when it holds nothing to look for.
pub fn sql(q: &Query) -> Option<String> {
    let mut conds: Vec<String> = vec![];
    for w in safe_words(&q.topic) {
        conds.push(format!(
            "(System.FileName LIKE '%{w}%' OR CONTAINS(*, '\"{w}*\"'))"
        ));
    }
    if let Some(n) = &q.file_name {
        if let Some(w) = safe_words(n).first() {
            conds.push(format!("System.FileName LIKE '%{w}%'"));
        }
    }
    let f = &q.filter;
    let mut kinds: Vec<String> = vec![];
    for c in &f.categories {
        match c {
            Category::Document => kinds.push("System.Kind = 'document'".into()),
            Category::Image => kinds.push("System.Kind = 'picture'".into()),
            Category::Video => kinds.push("System.Kind = 'video'".into()),
            Category::Audio => kinds.push("System.Kind = 'music'".into()),
            Category::Code => kinds.extend(
                CODE.iter()
                    .map(|e| format!("System.FileExtension = '.{e}'")),
            ),
            Category::Archive => kinds.extend(
                ARCHIVE
                    .iter()
                    .map(|e| format!("System.FileExtension = '.{e}'")),
            ),
            Category::Other => {}
        }
    }
    for e in &f.exts {
        if let Some(e) = safe_words(e).first() {
            kinds.push(format!("System.FileExtension = '.{e}'"));
        }
    }
    if !kinds.is_empty() {
        conds.push(format!("({})", kinds.join(" OR ")));
    }
    if let Some(t) = f.modified_from {
        conds.push(format!("System.DateModified >= '{}'", iso(t)));
    }
    if let Some(t) = f.modified_to {
        conds.push(format!("System.DateModified < '{}'", iso(t)));
    }
    if let Some(p) = &f.under {
        conds.push(format!(
            "System.ItemPathDisplay LIKE '{}%'",
            sql_str(p).replace('%', "")
        ));
    }
    if conds.is_empty() {
        return None;
    }
    conds.push("System.ItemUrl LIKE 'file:%'".into());
    conds.push(match q.kind {
        Kind::File => "System.ItemType <> 'Directory'".into(),
        Kind::Folder | Kind::Project => "System.ItemType = 'Directory'".into(),
    });
    for s in ["\\AppData\\", "\\node_modules\\", "\\.git\\"] {
        conds.push(format!("System.ItemPathDisplay NOT LIKE '%{s}%'"));
    }
    let order = match q.sort {
        Sort::Newest => "System.DateModified DESC",
        Sort::Oldest => "System.DateModified ASC",
        Sort::Relevance if q.topic.trim().is_empty() => "System.DateModified DESC",
        Sort::Relevance => "System.Search.Rank DESC",
    };
    Some(format!(
        "SELECT TOP {ASK} System.ItemPathDisplay, System.ItemName, System.Size, System.DateModified, System.FileExtension, System.ItemType, System.Search.AutoSummary FROM SystemIndex WHERE {} ORDER BY {order}",
        conds.join(" AND ")
    ))
}

/// Reads the SQL from the environment, so no quoting reaches the shell. One JSON array out.
const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$c = New-Object -ComObject ADODB.Connection
$c.Open("Provider=Search.CollatorDSO;Extended Properties='Application=Windows';")
$rs = New-Object -ComObject ADODB.Recordset
$rs.Open($env:ORBIT_FIND_SQL, $c)
$o = New-Object System.Collections.Generic.List[object]
while (-not $rs.EOF) {
  $f = $rs.Fields
  $m = 0
  $d = $f.Item(3).Value
  if ($d -is [datetime]) { $m = [DateTimeOffset]::new($d.ToUniversalTime()).ToUnixTimeSeconds() }
  $s = 0
  if ($f.Item(2).Value -ne $null) { $s = [int64]$f.Item(2).Value }
  $o.Add([pscustomobject]@{ p = [string]$f.Item(0).Value; n = [string]$f.Item(1).Value; s = $s; m = $m; e = [string]$f.Item(4).Value; t = [string]$f.Item(5).Value; a = [string]$f.Item(6).Value })
  $rs.MoveNext()
}
$rs.Close(); $c.Close()
'[' + (($o | ForEach-Object { $_ | ConvertTo-Json -Compress }) -join ',') + ']'
"#;

/// Run SQL against the Windows Search index. Kills the shell when `cancel` is set or after `limit`.
pub fn run(
    sql: &str,
    cancel: &AtomicBool,
    limit: Duration,
) -> Result<Vec<serde_json::Value>, Error> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            SCRIPT,
        ])
        .env("ORBIT_FIND_SQL", sql)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Error::Unavailable)?;
    let mut out = child.stdout.take().ok_or(Error::Unavailable)?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if cancel.load(Ordering::SeqCst) => {
                let _ = child.kill();
                return Err(Error::Cancelled);
            }
            Ok(None) if start.elapsed() > limit => {
                let _ = child.kill();
                return Err(Error::Unavailable);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => return Err(Error::Unavailable),
        }
    };
    let text = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(Error::Unavailable);
    }
    match serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}').trim()) {
        Ok(serde_json::Value::Array(rows)) => Ok(rows),
        _ => Err(Error::Unavailable),
    }
}

fn split(path: &str) -> (String, String) {
    let p = Path::new(path);
    (
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        p.parent()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )
}

fn hit(
    path: String,
    name: String,
    size: u64,
    modified: i64,
    is_dir: bool,
    snippet: Option<String>,
    topic: &[String],
) -> Hit {
    let (_, parent) = split(&path);
    let ext = if is_dir {
        String::new()
    } else {
        Path::new(&name)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let folded = fold(&name);
    let name_match = !topic.is_empty() && topic.iter().all(|w| folded.contains(&fold(w)));
    Hit {
        category: if is_dir {
            "folder"
        } else {
            Category::from_ext(&ext).as_str()
        },
        path,
        name,
        parent,
        ext,
        size,
        modified,
        is_dir,
        snippet: if name_match {
            None
        } else {
            snippet.filter(|s| !s.trim().is_empty())
        },
        name_match,
    }
}

fn skipped(path: &str) -> bool {
    // Not a file path: browser history and other items the index also holds.
    if path.starts_with("\\\\") {
        return true;
    }
    let l = path.to_lowercase();
    SKIP.iter().any(|s| l.contains(s))
}

/// Rows from `run` as hits: sensitive folders out, name matches first (for a relevance sort), at most `SHOWN`.
pub fn hits(rows: &[serde_json::Value], q: &Query) -> Vec<Hit> {
    let topic = safe_words(&q.topic);
    let mut out: Vec<Hit> = rows
        .iter()
        .filter_map(|r| {
            let path = r["p"].as_str()?.to_string();
            if skipped(&path) {
                return None;
            }
            let is_dir = r["t"].as_str() == Some("Directory");
            let snippet = r["a"]
                .as_str()
                .map(|s| s.chars().take(240).collect::<String>());
            Some(hit(
                path,
                r["n"].as_str().unwrap_or_default().to_string(),
                r["s"].as_u64().unwrap_or(0),
                r["m"].as_i64().unwrap_or(0),
                is_dir,
                snippet,
                &topic,
            ))
        })
        .collect();
    rank(&mut out, q);
    out.truncate(SHOWN);
    out
}

fn rank(out: &mut [Hit], q: &Query) {
    if q.sort != Sort::Relevance {
        return;
    }
    let hints: Vec<String> = q.path_hints.iter().map(|h| h.to_lowercase()).collect();
    // Stable: the index's own order (rank, then recency) decides inside each group.
    out.sort_by_key(|h| {
        let l = h.path.to_lowercase();
        let hinted = hints.iter().any(|x| l.contains(&format!("\\{x}\\")));
        (!h.name_match, !hinted)
    });
}

/// A name-only answer when Windows Search is off: the user's own folders, bounded in depth, entries and time.
pub fn walk(q: &Query, cancel: &AtomicBool) -> Vec<Hit> {
    let Ok(home) = std::env::var("USERPROFILE") else {
        return vec![];
    };
    let topic = safe_words(&q.topic);
    let folded: Vec<String> = topic.iter().map(|w| fold(w)).collect();
    let f = &q.filter;
    let start = Instant::now();
    let mut seen = 0usize;
    let mut found: Vec<Hit> = vec![];
    let mut stack: Vec<(PathBuf, u8)> = [
        "Desktop",
        "Documents",
        "Downloads",
        "Pictures",
        "Videos",
        "Music",
    ]
    .iter()
    .map(|d| (Path::new(&home).join(d), 0))
    .collect();
    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::SeqCst)
            || seen > 150_000
            || start.elapsed() > Duration::from_secs(4)
        {
            break;
        }
        let Ok(rd) = std::fs::read_dir(crate::discovery::long(&dir)) else {
            continue;
        };
        for e in rd.flatten() {
            seen += 1;
            let Ok(t) = e.file_type() else { continue };
            if t.is_symlink() {
                continue;
            }
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let is_dir = t.is_dir();
            if is_dir && depth < 6 && !skipped(&format!("{}\\", path.display())) {
                stack.push((path.clone(), depth + 1));
            }
            if is_dir != matches!(q.kind, Kind::Folder | Kind::Project) {
                continue;
            }
            let fname = fold(&name);
            if !folded.iter().all(|w| fname.contains(w)) {
                continue;
            }
            let ext = Path::new(&name)
                .extension()
                .map(|x| x.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let cat = Category::from_ext(&ext);
            if (!f.categories.is_empty() || !f.exts.is_empty())
                && !f.categories.contains(&cat)
                && !f.exts.contains(&ext)
            {
                continue;
            }
            let meta = e.metadata().ok();
            let modified = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            if f.modified_from.is_some_and(|t| modified < t)
                || f.modified_to.is_some_and(|t| modified >= t)
            {
                continue;
            }
            found.push(hit(
                path.to_string_lossy().into_owned(),
                name,
                meta.map(|m| m.len()).unwrap_or(0),
                modified,
                is_dir,
                None,
                &topic,
            ));
        }
    }
    match q.sort {
        Sort::Oldest => found.sort_by_key(|h| h.modified),
        _ => found.sort_by_key(|h| std::cmp::Reverse(h.modified)),
    }
    found.truncate(SHOWN);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::{parse, Clock};

    fn q(text: &str) -> Query {
        parse(
            text,
            &Clock {
                year: 2026,
                month: 11,
                day: 17,
                offset_secs: 0,
            },
        )
    }

    #[test]
    fn words_cannot_break_out_of_the_sql() {
        let mut query = q("x");
        query.topic = "a'b%c\"d); DROP".into();
        let s = sql(&query).unwrap();
        assert!(!s.contains('\'') || !s.contains("a'b"), "{s}");
        assert!(!s.contains("DROP);"), "{s}");
        assert_eq!(safe_words("a'b%c\"d"), ["a", "b", "c", "d"]);
    }

    #[test]
    fn pdf_from_last_week_becomes_type_and_date_conditions() {
        let s = sql(&q("find the pdf about networking I downloaded last week")).unwrap();
        assert!(s.contains("System.FileExtension = '.pdf'"), "{s}");
        assert!(s.contains("System.DateModified >= '2026-"), "{s}");
        assert!(s.contains("networking"), "{s}");
        assert!(s.contains("System.ItemType <> 'Directory'"), "{s}");
    }

    #[test]
    fn nothing_to_look_for_gives_no_query() {
        let mut query = q("x");
        query.topic.clear();
        query.file_name = None;
        assert!(sql(&query).is_none());
    }

    #[test]
    fn dates_are_utc_iso() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(1_700_000_000), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn name_matches_come_first_and_private_folders_are_dropped() {
        let rows = vec![
            serde_json::json!({"p": "C:\\u\\Docs\\notes.txt", "n": "notes.txt", "s": 1, "m": 5, "t": ".txt", "a": "about cats"}),
            serde_json::json!({"p": "C:\\u\\AppData\\cats.txt", "n": "cats.txt", "s": 1, "m": 5, "t": ".txt", "a": ""}),
            serde_json::json!({"p": "C:\\u\\Docs\\cats.txt", "n": "cats.txt", "s": 1, "m": 4, "t": ".txt", "a": ""}),
        ];
        let mut query = q("x");
        query.topic = "cats".into();
        let h = hits(&rows, &query);
        assert_eq!(h.len(), 2);
        assert!(h[0].name_match && h[0].name == "cats.txt");
        assert_eq!(h[1].snippet.as_deref(), Some("about cats"));
    }

    /// Live check against this PC's index; skipped where Windows Search is not running.
    #[test]
    fn live_index_answers_when_available() {
        let query = q("find the pdf about report");
        let Some(sql) = sql(&query) else { return };
        match run(&sql, &AtomicBool::new(false), Duration::from_secs(20)) {
            Ok(rows) => {
                let h = hits(&rows, &query);
                assert!(h.iter().all(|x| !x.path.is_empty()));
            }
            Err(e) => assert_eq!(e, Error::Unavailable),
        }
    }
}
