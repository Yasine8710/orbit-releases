//! Orbit Find at run time: searches go to Windows Search, Orbit keeps no index, no model and no cache of its own.
//! Result rows get short ids so the page never handles a path it could invent. Logs carry counts only, never a query,
//! a file name or file text.

use crate::Ev;
use orbit_find::winsearch::{self, Hit};
use orbit_find::{open, FindConfig};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;

/// How long one search may take before it gives up.
const LIMIT: Duration = Duration::from_secs(12);
/// Result ids kept for opening, previews and thumbnails; the oldest are dropped past this.
const KEEP: usize = 2000;
/// Result-row thumbnails are this many pixels on the longest side; the preview pane is larger.
const THUMB_PX: u32 = 96;
const PREVIEW_PX: u32 = 560;
/// PDFs bigger than this are not opened for a preview.
const PREVIEW_PDF_MAX: u64 = 150 << 20;

pub struct FindRt {
    store_dir: PathBuf,
    proxy: EventLoopProxy<Ev>,
    rt: tokio::runtime::Handle,
    cfg: Mutex<FindConfig>,
    search_cancel: Mutex<Option<Arc<AtomicBool>>>,
    search_gen: AtomicU64,
    next_id: AtomicI64,
    paths: Mutex<HashMap<i64, PathBuf>>,
    last_count: AtomicI64,
    shared: Mutex<Option<Arc<crate::pipeline::Shared>>>,
}

impl FindRt {
    pub fn new(
        store_dir: &Path,
        proxy: EventLoopProxy<Ev>,
        rt: tokio::runtime::Handle,
    ) -> Arc<FindRt> {
        let cfg = std::fs::read_to_string(store_dir.join("find.json"))
            .map(|t| FindConfig::from_json(&t))
            .unwrap_or_default();
        Arc::new(FindRt {
            store_dir: store_dir.to_path_buf(),
            proxy,
            rt,
            cfg: Mutex::new(cfg),
            search_cancel: Mutex::new(None),
            search_gen: AtomicU64::new(0),
            next_id: AtomicI64::new(1),
            paths: Mutex::new(HashMap::new()),
            last_count: AtomicI64::new(-1),
            shared: Mutex::new(None),
        })
    }

    /// Gives the runtime the provider access it needs for the optional model help.
    pub fn set_shared(&self, s: Arc<crate::pipeline::Shared>) {
        *self.shared.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
    }

    pub fn config(&self) -> FindConfig {
        self.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn enabled(&self) -> bool {
        self.config().enabled
    }

    pub fn set_config(&self, next: FindConfig) {
        let _ = std::fs::write(self.store_dir.join("find.json"), next.to_json());
        *self.cfg.lock().unwrap_or_else(|e| e.into_inner()) = next;
        let _ = self.proxy.send_event(Ev::FindStatus);
    }

    /// Nothing to start: there is no index to build. Removes what older versions left behind.
    pub fn start(&self) {
        let old = self.store_dir.join("find");
        if old.is_dir() {
            let _ = std::fs::remove_dir_all(old);
        }
    }

    /// Everything the Settings page shows.
    pub fn status(&self) -> Value {
        json!({
            "config": serde_json::to_value(self.config()).unwrap_or(Value::Null),
            "lastCount": self.last_count.load(Ordering::SeqCst),
        })
    }

    fn remember(&self, hits: &[Hit]) -> Vec<i64> {
        let mut map = self.paths.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() + hits.len() > KEEP {
            map.clear();
        }
        hits.iter()
            .map(|h| {
                let id = self.next_id.fetch_add(1, Ordering::SeqCst);
                map.insert(id, PathBuf::from(&h.path));
                id
            })
            .collect()
    }

    /// Run a search for the Find window. A new search cancels the previous one. The answer arrives as `Ev::FindResults`.
    pub fn search(self: &Arc<Self>, id: u64, text: String) {
        if !self.enabled() {
            let _ = self.proxy.send_event(Ev::FindResults(
                json!({"id": id, "ok": false, "notice": "off"}),
            ));
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        if let Some(old) = self
            .search_cancel
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(cancel.clone())
        {
            old.store(true, Ordering::SeqCst);
        }
        self.search_gen.store(id, Ordering::SeqCst);
        let me = self.clone();
        let llm = self.config().llm_fallback;
        let shared = self
            .shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let handle = self.rt.clone();
        self.rt.spawn_blocking(move || {
            let began = Instant::now();
            let (y, mo, d, h, mi, s) = orbit_win::time::local_now();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|x| x.as_secs() as i64)
                .unwrap_or(0);
            let clock = orbit_find::query::Clock::from_local(
                y as i32, mo as u32, d as u32, h as u32, mi as u32, s as u32, now,
            );
            let mut q = orbit_find::query::parse(&text, &clock);
            // Hard requests may get a model's reading, only if the user turned that on and only their own words go out.
            if llm && orbit_find::query::needs_llm(&q) {
                if let Some(shared) = shared.as_ref() {
                    if let Some(better) =
                        handle.block_on(crate::find_llm::interpret(shared, &text, &clock))
                    {
                        q = better;
                    }
                }
            }
            let mut basic = false;
            let hits = match winsearch::sql(&q) {
                None => vec![],
                Some(sql) => match winsearch::run(&sql, &cancel, LIMIT) {
                    Ok(rows) => winsearch::hits(&rows, &q),
                    Err(winsearch::Error::Cancelled) => return,
                    Err(winsearch::Error::Unavailable) => {
                        basic = true;
                        winsearch::walk(&q, &cancel)
                    }
                },
            };
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            me.last_count.store(hits.len() as i64, Ordering::SeqCst);
            let ids = me.remember(&hits);
            let payload = results_json(
                id,
                &q,
                &hits,
                &ids,
                basic,
                began.elapsed().as_millis() as u64,
            );
            let _ = me.proxy.send_event(Ev::FindResults(payload));
        });
    }

    /// Drives that may hold a result. The checks in `open::validate` still refuse links, network paths and the like.
    fn root_paths(&self) -> Vec<PathBuf> {
        orbit_win::fileid::fixed_drives()
    }

    fn path_of(&self, file_id: i64) -> Option<PathBuf> {
        self.paths
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&file_id)
            .cloned()
    }

    pub fn open(&self, file_id: i64, confirm: bool, folder: bool) -> Value {
        let Some(path) = self.path_of(file_id) else {
            return json!({"ok": false, "error": "missing"});
        };
        let target = if folder {
            path.parent().map(Path::to_path_buf).unwrap_or(path.clone())
        } else {
            path.clone()
        };
        match open::validate(&target, &self.root_paths()) {
            Ok(plan) => {
                if plan.needs_confirm && !confirm && !folder {
                    return json!({"ok": false, "error": "confirm"});
                }
                json!({"ok": orbit_win::shell::open_path(&plan.path)})
            }
            Err(e) => json!({"ok": false, "error": format!("{e:?}").to_lowercase()}),
        }
    }

    pub fn reveal(&self, file_id: i64) -> Value {
        let Some(path) = self.path_of(file_id) else {
            return json!({"ok": false, "error": "missing"});
        };
        match open::validate(&path, &self.root_paths()) {
            Ok(plan) => json!({"ok": orbit_win::shell::reveal(&plan.path)}),
            Err(e) => json!({"ok": false, "error": format!("{e:?}").to_lowercase()}),
        }
    }

    pub fn copy_path(&self, file_id: i64) -> bool {
        match self.path_of(file_id) {
            Some(p) => {
                orbit_win::clipboard::set_text(&p.to_string_lossy());
                true
            }
            None => false,
        }
    }

    // ---- thumbnails and previews (slow work runs on blocking threads; the Shell keeps its own thumbnail cache) ----

    fn checked(&self, file_id: i64) -> Result<(PathBuf, u64), open::OpenError> {
        let path = self.path_of(file_id).ok_or(open::OpenError::Missing)?;
        let path = orbit_find::preview::validate(&path, &self.root_paths())?;
        let size = std::fs::metadata(&path)
            .map_err(|_| open::OpenError::Missing)?
            .len();
        Ok((path, size))
    }

    /// A small picture for a result row as a `data:image/png;base64,...` URL, made by the Shell. None when the file has
    /// no content thumbnail (the page keeps its category icon). Blocks: call it from a blocking thread.
    pub fn thumbnail(&self, file_id: i64) -> Option<String> {
        let (path, _) = self.checked(file_id).ok()?;
        orbit_win::thumbs::thumbnail_png(&path, THUMB_PX, orbit_win::thumbs::Mode::ThumbnailOnly)
            .map(|p| png_url(&p))
    }

    /// What the preview pane shows: `{ok, kind, data | text, truncated}`. Blocks.
    pub fn preview(&self, file_id: i64) -> Value {
        use orbit_find::preview::{self as pv, Kind};
        let (path, size) = match self.checked(file_id) {
            Ok(v) => v,
            Err(e) => return json!({"ok": false, "error": format!("{e:?}").to_lowercase()}),
        };
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let image = |png: Option<Vec<u8>>| match png {
            Some(p) => json!({"ok": true, "kind": "image", "data": png_url(&p)}),
            None => json!({"ok": true, "kind": "none"}),
        };
        match pv::kind_of(&ext) {
            Kind::Text => match pv::text_head(&path) {
                Ok(h) => {
                    json!({"ok": true, "kind": "text", "text": h.text, "truncated": h.truncated})
                }
                Err(_) => json!({"ok": true, "kind": "none"}),
            },
            Kind::Image => image(orbit_win::thumbs::thumbnail_png(
                &path,
                PREVIEW_PX,
                orbit_win::thumbs::Mode::Any,
            )),
            Kind::Pdf if size <= PREVIEW_PDF_MAX => image(
                orbit_win::pdfpage::PdfDoc::open(&path).and_then(|d| d.render_png(1, PREVIEW_PX)),
            ),
            Kind::Pdf => json!({"ok": true, "kind": "none"}),
            Kind::Video => {
                let frame = orbit_win::video::extract_frames(&path, 1, 1, PREVIEW_PX)
                    .ok()
                    .and_then(|mut f| f.pop());
                image(frame.and_then(|f| orbit_win::thumbs::encode_png(f.width, f.height, &f.rgba)))
            }
            _ => image(orbit_win::thumbs::thumbnail_png(
                &path,
                PREVIEW_PX,
                orbit_win::thumbs::Mode::ThumbnailOnly,
            )),
        }
    }

    /// Run `thumbnail` on a blocking thread and resolve the page's pending `findThumb` call with the URL or null.
    pub fn thumbnail_async(self: &Arc<Self>, file_id: i64, reply: u64) {
        let me = self.clone();
        self.rt.spawn_blocking(move || {
            let v = me.thumbnail(file_id).map_or(Value::Null, Value::String);
            let _ = me.proxy.send_event(Ev::FindResolve(reply, v));
        });
    }

    /// Run `preview` on a blocking thread and resolve the page's pending `findPreview` call.
    pub fn preview_async(self: &Arc<Self>, file_id: i64, reply: u64) {
        let me = self.clone();
        self.rt.spawn_blocking(move || {
            let v = me.preview(file_id);
            let _ = me.proxy.send_event(Ev::FindResolve(reply, v));
        });
    }
}

fn png_url(png: &[u8]) -> String {
    use base64::Engine as _;
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

fn results_json(
    id: u64,
    q: &orbit_find::query::Query,
    hits: &[Hit],
    ids: &[i64],
    basic: bool,
    ms: u64,
) -> Value {
    use orbit_find::query::{Action, Kind};
    let rows: Vec<Value> = hits
        .iter()
        .zip(ids)
        .map(|(h, id)| {
            let why = if h.name_match { "name" } else { "text" };
            json!({"id": id, "name": h.name, "parent": h.parent, "path": h.path, "ext": h.ext, "category": h.category, "size": h.size, "modified": h.modified, "snippet": h.snippet, "page": null, "atMs": null, "why": [why]})
        })
        .collect();
    // The first hit is clearly the one when it is the only name match.
    let clear_winner =
        hits.first().is_some_and(|h| h.name_match) && hits.get(1).is_none_or(|h| !h.name_match);
    json!({
        "id": id, "ok": true, "hits": rows, "clearWinner": clear_winner,
        "notice": if basic { Some("basic") } else { None },
        "action": match q.action { Action::Open => "open", Action::Reveal => "reveal", Action::Search => "search" },
        "kind": match q.kind { Kind::File => "file", Kind::Folder => "folder", Kind::Project => "project" },
        "ms": ms,
    })
}
