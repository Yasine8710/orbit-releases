use crate::stream::{stream_text, Mode};
use crate::{check_input, guarded, CancellationToken, ErrorKind, OnDelta, Provider, ProviderError};
use async_trait::async_trait;
use orbit_core::chat::{message_parts, AttachmentKind, ChatMessage, Role};
use orbit_core::prompts::CompletionRequest;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Duration;

pub const DEFAULT_URL: &str = "http://127.0.0.1:11434";
/// Local models can be slow, especially on first load.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Quitting Orbit waits at most this long for Ollama.
const UNLOAD_TIMEOUT: Duration = Duration::from_secs(2);
/// Every (server, model) Orbit asked for since it started: only these are unloaded at exit.
static USED: Mutex<BTreeSet<(String, String)>> = Mutex::new(BTreeSet::new());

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
        let res = self
            .client
            .post(format!("{}/api/chat", self.base))
            .json(&body)
            .send()
            .await
            .map_err(|_| {
                ProviderError::new(
                    ErrorKind::Network,
                    "Ollama is not running. Start it and try again.",
                )
            })?;
        let status = res.status();
        if !status.is_success() {
            if status.as_u16() == 404 {
                return Err(ProviderError::new(
                    ErrorKind::Provider,
                    &format!(
                        "Model \"{}\" not found. Run: ollama pull {}",
                        self.model, self.model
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
            "Model \"llama3.2\" not found. Run: ollama pull llama3.2"
        );
        let base = serve("500 Internal Server Error", vec![], 0).await;
        let e = Ollama::with_base("m", &base)
            .complete(&req(), &CancellationToken::new(), None)
            .await
            .unwrap_err();
        assert_eq!(e.message, "Ollama error (500).");
    }

    #[tokio::test]
    async fn not_running_is_a_clear_network_error() {
        let e = Ollama::with_base("m", "http://127.0.0.1:1")
            .complete(&req(), &CancellationToken::new(), None)
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Network);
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
