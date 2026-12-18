use crate::stream::{stream_text, LineSplitter, Mode};
use crate::{check_input, guarded, CancellationToken, ErrorKind, OnDelta, Provider, ProviderError};
use async_trait::async_trait;
use futures_util::StreamExt;
use orbit_core::chat::{message_parts, AttachmentKind, ChatMessage, Role};
use orbit_core::prompts::CompletionRequest;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DEFAULT_URL: &str = "http://127.0.0.1:11434";
/// Local models can be slow, especially on first load.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Quitting Orbit waits at most this long for Ollama.
const UNLOAD_TIMEOUT: Duration = Duration::from_secs(2);
/// Every (server, model) Orbit asked for since it started: only these are unloaded at exit.
static USED: Mutex<BTreeSet<(String, String)>> = Mutex::new(BTreeSet::new());
/// The `ollama serve` Orbit started itself (#113). Quitting stops this one only; a server the user started stays.
static STARTED: Mutex<Option<std::process::Child>> = Mutex::new(None);
/// How long a request waits for the server Orbit just started.
const START_WAIT: Duration = Duration::from_secs(30); // a cold start measured 12.9 s

fn not_running() -> ProviderError {
    ProviderError::new(
        ErrorKind::Network,
        "Ollama is not running. Start it and try again.",
    )
}

async fn answers(base: &str) -> bool {
    client()
        .get(format!("{base}/api/version"))
        .timeout(Duration::from_secs(2))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

/// Where the `ollama` program may be: PATH first, then the per-user Windows install folder.
fn programs() -> Vec<std::path::PathBuf> {
    if cfg!(test) {
        return vec!["orbit-test-no-such-ollama".into()]; // tests never start a real server
    }
    let mut out = vec![std::path::PathBuf::from("ollama")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|_| cfg!(windows)) {
        out.push(std::path::Path::new(&local).join(r"Programs\Ollama\ollama.exe"));
    }
    out
}

fn spawn_serve(base: &str) -> Result<std::process::Child, ProviderError> {
    for program in programs() {
        let mut cmd = std::process::Command::new(program);
        cmd.arg("serve")
            .env("OLLAMA_HOST", base.trim_start_matches("http://"))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        if let Ok(child) = cmd.spawn() {
            return Ok(child);
        }
    }
    Err(ProviderError::new(
        ErrorKind::Network,
        "Ollama is not installed. Get it from ollama.com/download.",
    ))
}

/// Starts `ollama serve` when the local server does not answer, then waits until it does.
pub async fn ensure_running(base: &str) -> Result<(), ProviderError> {
    if !is_loopback_url(base) {
        return Err(not_running());
    }
    if answers(base).await {
        return Ok(());
    }
    {
        let mut started = STARTED.lock().unwrap();
        let alive = started
            .as_mut()
            .is_some_and(|c| matches!(c.try_wait(), Ok(None)));
        if !alive {
            *started = Some(spawn_serve(base)?);
        }
    }
    let deadline = Instant::now() + START_WAIT;
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if answers(base).await {
            return Ok(());
        }
    }
    Err(not_running())
}

/// Stops the server Orbit started, for when Orbit quits.
pub fn stop_started() {
    if let Some(mut child) = STARTED.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

pub struct Ollama {
    pub model: String,
    pub base: String,
    /// How long Ollama keeps the model loaded after an answer (`15m`); empty leaves it to Ollama.
    pub keep_alive: String,
    client: reqwest::Client,
}

/// Only this PC may be reached: text must never leave it through this provider.
pub fn is_loopback_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']')
            .next()
            .map(|h| format!("[{h}]"))
            .unwrap_or_default()
    } else {
        authority
            .rsplit_once(':')
            .filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit()))
            .map(|(h, _)| h)
            .unwrap_or(authority)
            .to_string()
    };
    matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]")
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("client")
}

/// Frees the memory of the models Orbit used, for when Orbit quits. The Ollama server keeps running: other apps may use it.
pub async fn unload_used() {
    let used = std::mem::take(&mut *USED.lock().unwrap());
    unload(used).await;
}

async fn unload(used: BTreeSet<(String, String)>) {
    if used.is_empty() {
        return;
    }
    let client = client();
    // No prompt and keep_alive 0: Ollama unloads the model, and never loads one for this.
    let all = async {
        for (base, model) in used {
            let _ = client
                .post(format!("{base}/api/generate"))
                .json(&json!({ "model": model, "keep_alive": 0 }))
                .send()
                .await;
        }
    };
    let _ = tokio::time::timeout(UNLOAD_TIMEOUT, all).await;
}

/// Where Ollama downloads models from. Orbit only asks it for a model's size, by name.
const REGISTRY: &str = "https://registry.ollama.ai";

/// The models on this PC, as Ollama names them (`llama3.2:latest`). `None` when Ollama does not answer.
pub async fn installed(base: &str) -> Option<Vec<String>> {
    let res = client()
        .get(format!("{base}/api/tags"))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    let v: Value = res.json().await.ok()?;
    let models = v["models"].as_array()?;
    Some(
        models
            .iter()
            .filter_map(|m| m["name"].as_str().map(str::to_string))
            .collect(),
    )
}

/// `llama3.2` means `llama3.2:latest`.
fn with_tag(model: &str) -> String {
    let name = model.rsplit('/').next().unwrap_or(model);
    if name.contains(':') {
        model.to_string()
    } else {
        format!("{model}:latest")
    }
}

pub fn is_installed(models: &[String], model: &str) -> bool {
    let want = with_tag(model);
    models.iter().any(|m| m.eq_ignore_ascii_case(&want))
}

/// Download size in bytes; `None` when it cannot be told (offline, or a model from another site).
pub async fn download_size(model: &str) -> Option<u64> {
    size_from(REGISTRY, model).await
}

async fn size_from(registry: &str, model: &str) -> Option<u64> {
    let full = with_tag(model);
    let (name, tag) = full.rsplit_once(':')?;
    let path = match name.split('/').collect::<Vec<_>>()[..] {
        [one] => format!("library/{one}"),
        [_, _] if !name.contains("..") => name.to_string(),
        _ => return None,
    };
    let res = client()
        .get(format!("{registry}/v2/{path}/manifests/{tag}"))
        .header(
            "accept",
            "application/vnd.docker.distribution.manifest.v2+json",
        )
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    let v: Value = res.json().await.ok()?;
    let layers = v["layers"].as_array()?;
    Some(layers.iter().filter_map(|l| l["size"].as_u64()).sum())
}

/// Downloads a model through Ollama and reports the percentage done. Cancelling drops the connection, which stops
/// Ollama's download; it keeps what it has and continues from there next time.
pub async fn pull(
    base: &str,
    model: &str,
    size: Option<u64>,
    cancel: &CancellationToken,
    mut on_percent: impl FnMut(u8),
) -> Result<(), ProviderError> {
    let failed = || ProviderError::new(ErrorKind::Network, "Download failed. Try again.");
    let work = async {
        let send = || {
            client()
                .post(format!("{base}/api/pull"))
                .json(&json!({ "model": model }))
                .send()
        };
        let res = match send().await {
            Ok(r) => r,
            Err(_) => {
                ensure_running(base).await?;
                send().await.map_err(|_| not_running())?
            }
        };
        let (mut lines, mut body) = (LineSplitter::default(), res.bytes_stream());
        let mut layers: HashMap<String, (u64, u64)> = HashMap::new(); // digest: (done, total)
        let mut finished = false;
        loop {
            let chunk = body.next().await;
            let ready = match &chunk {
                Some(Ok(c)) => lines.push(c),
                Some(Err(_)) => return Err(failed()),
                None => lines.finish().into_iter().collect(),
            };
            for line in ready {
                let v: Value = serde_json::from_str(&line).unwrap_or_default();
                if let Some(e) = v["error"].as_str() {
                    return Err(if e.contains("does not exist") || e.contains("not found") {
                        ProviderError::new(
                            ErrorKind::NoModel,
                            "Ollama does not know this model. Check the name.",
                        )
                    } else {
                        failed()
                    });
                }
                finished |= v["status"] == "success";
                if let (Some(d), Some(total)) = (v["digest"].as_str(), v["total"].as_u64()) {
                    layers.insert(d.into(), (v["completed"].as_u64().unwrap_or(0), total));
                    let done: u64 = layers.values().map(|l| l.0).sum();
                    let all: u64 = layers.values().map(|l| l.1).sum();
                    // Layers are announced one by one, so the size known beforehand is the better total.
                    let all = all.max(size.unwrap_or(0)).max(1);
                    on_percent((done * 100 / all).min(100) as u8);
                }
            }
            if chunk.is_none() {
                return if finished { Ok(()) } else { Err(failed()) };
            }
        }
    };
    tokio::select! {
        _ = cancel.cancelled() => Err(ProviderError::new(ErrorKind::Cancelled, "Cancelled.")),
        r = work => r,
    }
}

impl Ollama {
    pub fn new(model: &str) -> Self {
        Self::with_base(model, DEFAULT_URL)
    }

    pub fn with_base(model: &str, base: &str) -> Self {
        Ollama {
            model: model.into(),
            base: base.trim_end_matches('/').into(),
            keep_alive: String::new(),
            client: client(),
        }
    }

    async fn run(
        &self,
        req: &CompletionRequest,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError> {
        let streaming = on_delta.is_some();
        let mut body = json!({
            "model": self.model,
            "stream": streaming,
            "think": false, // a thinking model (qwen3.5) spends the token limit thinking and answers nothing; others ignore it
            "options": { "num_predict": crate::max_tokens(req) },
            "messages": messages(req),
        });
        if !self.keep_alive.is_empty() {
            body["keep_alive"] = json!(self.keep_alive);
        }
        USED.lock()
            .unwrap()
            .insert((self.base.clone(), self.model.clone()));
        let send = || {
            self.client
                .post(format!("{}/api/chat", self.base))
                .json(&body)
                .send()
        };
        let res = match send().await {
            Ok(r) => r,
            Err(_) => {
                ensure_running(&self.base).await?;
                send().await.map_err(|_| not_running())?
            }
        };
        let status = res.status();
        if !status.is_success() {
            if status.as_u16() == 404 {
                return Err(ProviderError::new(
                    ErrorKind::NoModel,
                    &format!(
                        "Model \"{}\" is not installed. Download it in Settings, AI provider.",
                        self.model
                    ),
                ));
            }
            return Err(ProviderError::new(
                ErrorKind::Provider,
                &format!("Ollama error ({}).", status.as_u16()),
            ));
        }
        let text = match on_delta {
            Some(cb) => stream_text(res, Mode::Ndjson, delta, cb).await?,
            None => {
                let v: Value = res.json().await.map_err(|_| {
                    ProviderError::new(ErrorKind::Provider, "Empty response from Ollama.")
                })?;
                v["message"]["content"].as_str().unwrap_or("").to_string()
            }
        };
        if text.is_empty() {
            return Err(ProviderError::new(
                ErrorKind::Provider,
                "Empty response from Ollama.",
            ));
        }
        Ok(text)
    }
}

/// One message in Ollama's shape: images ride along as base64 (a vision model is needed to see them).
pub fn message(m: &ChatMessage) -> Value {
    let role = if m.role == Role::Assistant {
        "assistant"
    } else {
        "user"
    };
    if m.attachments.is_none() {
        return json!({ "role": role, "content": m.content });
    }
    let p = message_parts(m);
    let mut v = json!({ "role": role, "content": p.text });
    if !p.images.is_empty() {
        v["images"] = Value::Array(p.images.iter().map(|a| json!(a.data)).collect());
    }
    v
}

fn messages(req: &CompletionRequest) -> Value {
    let mut v = vec![json!({ "role": "system", "content": req.system })];
    match &req.messages {
        Some(ms) => v.extend(ms.iter().map(message)),
        None => v.push(json!({ "role": "user", "content": req.prompt })),
    }
    Value::Array(v)
}

/// Text of one streamed line; the last one only says done.
pub fn delta(data: &str) -> Result<String, ProviderError> {
    let Ok(l) = serde_json::from_str::<Value>(data) else {
        return Ok(String::new());
    };
    if l.get("error").is_some_and(|e| !e.is_null()) {
        return Err(ProviderError::new(ErrorKind::Provider, "Ollama error."));
    }
    Ok(l["message"]["content"].as_str().unwrap_or("").to_string())
}

#[async_trait]
impl Provider for Ollama {
    fn id(&self) -> &str {
        "ollama"
    }

    async fn complete(
        &self,
        req: &CompletionRequest,
        cancel: &CancellationToken,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError> {
        if req.messages.iter().flatten().any(|m| {
            m.attachments
                .iter()
                .flatten()
                .any(|a| a.kind == AttachmentKind::Pdf)
        }) {
            return Err(ProviderError::new(
                ErrorKind::Provider,
                "Ollama cannot read PDF files. Attach text or images instead.",
            ));
        }
        if !is_loopback_url(&self.base) {
            return Err(ProviderError::new(
                ErrorKind::Provider,
                "Ollama must run on this PC (localhost only).",
            ));
        }
        check_input(req)?;
        guarded(
            cancel,
            crate::timeout_for(req, TIMEOUT),
            "The local model took too long to answer.",
            self.run(req, on_delta),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::complete;
    use crate::testutil::{serve, serve_capture};

    fn req() -> CompletionRequest {
        CompletionRequest {
            action_id: "fix".into(),
            text: "hi".into(),
            target_language: "English".into(),
            system: "s".into(),
            prompt: "p".into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_loopback_is_allowed() {
        for ok in [
            "http://127.0.0.1:11434",
            "http://localhost:11434",
            "http://localhost",
            "http://[::1]:11434/x",
        ] {
            assert!(is_loopback_url(ok), "{ok}");
        }
        for bad in [
            "https://127.0.0.1:11434",
            "http://example.com:11434",
            "http://127.0.0.1.evil.com",
            "http://192.168.1.5:11434",
            "127.0.0.1",
            "http://localhost.evil.com",
        ] {
            assert!(!is_loopback_url(bad), "{bad}");
        }
    }

    #[test]
    fn delta_reads_message_content() {
        assert_eq!(
            delta(r#"{"message":{"content":"Hi"},"done":false}"#).unwrap(),
            "Hi"
        );
        assert_eq!(delta(r#"{"done":true}"#).unwrap(), "");
        assert_eq!(
            delta(r#"{"error":"boom"}"#).unwrap_err().kind,
            ErrorKind::Provider
        );
    }

    #[tokio::test]
    async fn streams_ndjson() {
        let body = "{\"message\":{\"content\":\"Hel\"}}\n{\"message\":{\"content\":\"lo\"}}\n{\"done\":true}\n";
        let base = serve("200 OK", body.as_bytes().to_vec(), 20).await;
        let o = Ollama::with_base("m", &base);
        let mut cb = |_: &str| {};
        assert_eq!(
            complete(&o, &req(), &CancellationToken::new(), Some(&mut cb))
                .await
                .unwrap(),
            "Hello"
        );
    }

    #[tokio::test]
    async fn keep_alive_is_sent_only_when_chosen() {
        for (keep, sent) in [("", false), ("15m", true)] {
            let (base, seen) =
                serve_capture("200 OK", br#"{"message":{"content":"Hi"}}"#.to_vec()).await;
            let mut o = Ollama::with_base("m", &base);
            o.keep_alive = keep.into();
            complete(&o, &req(), &CancellationToken::new(), None)
                .await
                .unwrap();
            let r = seen.lock().unwrap()[0].clone();
            assert_eq!(r.contains("\"keep_alive\":\"15m\""), sent, "{r}");
            assert_eq!(r.contains("keep_alive"), sent, "{r}");
            assert!(r.contains("\"think\":false"), "{r}");
            let used = USED.lock().unwrap();
            assert!(used.contains(&(base, "m".to_string())), "remembered");
        }
    }

    #[tokio::test]
    async fn installed_models_are_matched_with_their_tag() {
        let body = br#"{"models":[{"name":"llama3.2:latest"},{"name":"qwen3.5:4b"}]}"#;
        let base = serve("200 OK", body.to_vec(), 0).await;
        let have = installed(&base).await.unwrap();
        for yes in ["llama3.2", "llama3.2:latest", "qwen3.5:4b"] {
            assert!(is_installed(&have, yes), "{yes}");
        }
        for no in ["qwen3.5", "llama3.2:1b", "me/llama3.2"] {
            assert!(!is_installed(&have, no), "{no}");
        }
        assert!(installed("http://127.0.0.1:1").await.is_none());
    }

    #[tokio::test]
    async fn size_adds_up_the_layers() {
        let (base, seen) = serve_capture(
            "200 OK",
            br#"{"layers":[{"size":70},{"size":30}]}"#.to_vec(),
        )
        .await;
        assert_eq!(size_from(&base, "qwen3.5:4b").await, Some(100));
        assert_eq!(size_from(&base, "me/m").await, Some(100));
        assert_eq!(size_from(&base, "hf.co/me/m").await, None);
        let seen = seen.lock().unwrap();
        assert!(seen[0].starts_with("GET /v2/library/qwen3.5/manifests/4b "));
        assert!(seen[1].starts_with("GET /v2/me/m/manifests/latest "));
    }

    async fn pulled(body: &str, size: Option<u64>) -> (Result<(), ProviderError>, Vec<u8>) {
        let base = serve("200 OK", body.as_bytes().to_vec(), 25).await;
        let mut seen = vec![];
        let r = pull(&base, "m", size, &CancellationToken::new(), |p| {
            seen.push(p)
        })
        .await;
        (r, seen)
    }

    #[tokio::test]
    async fn pull_reports_progress_and_needs_the_final_success() {
        let a = r#"{"status":"pulling a","digest":"a","total":10,"completed":10}"#;
        let b = r#"{"status":"pulling b","digest":"b","total":90,"completed":45}"#;
        let done = r#"{"status":"success"}"#;
        let (r, seen) = pulled(&format!("{a}\n{b}\n{done}\n"), Some(100)).await;
        assert!(r.is_ok());
        assert_eq!(seen, [10, 55]);
        let (r, _) = pulled(&format!("{a}\n"), None).await;
        assert_eq!(r.unwrap_err().message, "Download failed. Try again.");
        let unknown = r#"{"error":"pull model manifest: file does not exist"}"#;
        let (r, _) = pulled(unknown, None).await;
        assert_eq!(r.unwrap_err().kind, ErrorKind::NoModel);
    }

    #[tokio::test]
    async fn pull_can_be_cancelled() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap()); // accepts, never answers
        let c = CancellationToken::new();
        let c2 = c.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            c2.cancel();
        });
        let r = pull(&base, "m", None, &c, |_| {}).await;
        assert_eq!(r.unwrap_err().kind, ErrorKind::Cancelled);
    }

    #[tokio::test]
    async fn quitting_unloads_each_used_model() {
        let (base, seen) = serve_capture("200 OK", b"{}".to_vec()).await;
        unload([(base.clone(), "a".into()), (base, "b".into())].into()).await;
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        for (r, model) in seen.iter().zip(["a", "b"]) {
            assert!(r.starts_with("POST /api/generate "), "{r}");
            let body: Value = serde_json::from_str(r.split("\r\n\r\n").nth(1).unwrap()).unwrap();
            assert_eq!(body, json!({ "model": model, "keep_alive": 0 }));
        }
    }

    #[tokio::test]
    async fn quitting_does_not_hang_on_a_silent_server() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap()); // accepts, never answers
        let t = std::time::Instant::now();
        unload([(base, "m".into())].into()).await;
        assert!(t.elapsed() < UNLOAD_TIMEOUT + Duration::from_secs(1));
        unload([("http://127.0.0.1:1".into(), "m".into())].into()).await; // not running: no panic
    }

    #[tokio::test]
    async fn missing_model_and_server_errors() {
        let base = serve("404 Not Found", vec![], 0).await;
        let e = Ollama::with_base("llama3.2", &base)
            .complete(&req(), &CancellationToken::new(), None)
            .await
            .unwrap_err();
        assert_eq!(
            e.message,
            "Model \"llama3.2\" is not installed. Download it in Settings, AI provider."
        );
        assert_eq!(e.kind, ErrorKind::NoModel);
        let base = serve("500 Internal Server Error", vec![], 0).await;
        let e = Ollama::with_base("m", &base)
            .complete(&req(), &CancellationToken::new(), None)
            .await
            .unwrap_err();
        assert_eq!(e.message, "Ollama error (500).");
    }

    #[tokio::test]
    async fn not_running_and_not_installed_says_how_to_get_it() {
        let e = Ollama::with_base("m", "http://127.0.0.1:1")
            .complete(&req(), &CancellationToken::new(), None)
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Network);
        assert_eq!(
            e.message,
            "Ollama is not installed. Get it from ollama.com/download."
        );
        assert!(STARTED.lock().unwrap().is_none(), "nothing started");
    }

    #[tokio::test]
    async fn a_running_server_is_used_as_it_is() {
        let base = serve("200 OK", br#"{"version":"0.1"}"#.to_vec(), 0).await;
        ensure_running(&base).await.unwrap();
        assert!(STARTED.lock().unwrap().is_none(), "nothing started");
    }

    #[tokio::test]
    async fn a_remote_server_is_never_started() {
        let e = ensure_running("http://192.0.2.1:11434").await.unwrap_err();
        assert_eq!(e.message, "Ollama is not running. Start it and try again.");
    }

    #[tokio::test]
    async fn remote_hosts_are_refused_before_any_request() {
        let e = Ollama::with_base("m", "http://example.com:11434")
            .complete(&req(), &CancellationToken::new(), None)
            .await
            .unwrap_err();
        assert_eq!(e.message, "Ollama must run on this PC (localhost only).");
    }
}
