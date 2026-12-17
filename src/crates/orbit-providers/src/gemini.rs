use crate::stream::{stream_text, Mode};
use crate::{CancellationToken, ErrorKind, OnDelta, Provider, ProviderError};
use async_trait::async_trait;
use orbit_core::chat::{message_parts, ChatMessage, Role};
use orbit_core::prompts::CompletionRequest;
use serde_json::{json, Value};
use std::time::Duration;

pub const BASE: &str = "https://generativelanguage.googleapis.com/v1beta/models";
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_INPUT_CHARS: usize = 20_000;

pub struct Gemini {
    pub api_key: Option<String>,
    pub model: String,
    pub base: String,
    client: reqwest::Client,
}

impl Gemini {
    pub fn new(api_key: Option<String>, model: &str) -> Self {
        Self::with_base(api_key, model, BASE)
    }

    pub fn with_base(api_key: Option<String>, model: &str, base: &str) -> Self {
        Gemini {
            api_key,
            model: model.into(),
            base: base.into(),
            client: crate::shared_client().clone(),
        }
    }
}

/// One message in Gemini's shape: its text, then each attached image or PDF inline.
pub fn content(m: &ChatMessage) -> Value {
    let p = message_parts(m);
    let mut parts: Vec<Value> = vec![];
    if !p.text.is_empty() {
        parts.push(json!({ "text": p.text }));
    }
    for a in p.images.iter().chain(p.pdfs.iter()) {
        parts.push(json!({ "inlineData": { "mimeType": a.mime, "data": a.data } }));
    }
    json!({ "role": if m.role == Role::Assistant { "model" } else { "user" }, "parts": parts })
}

fn contents(req: &CompletionRequest) -> Value {
    match &req.messages {
        Some(ms) => Value::Array(ms.iter().map(content).collect()),
        None => json!([{ "role": "user", "parts": [{ "text": req.prompt }] }]),
    }
}

/// Text of one streamed chunk, without the model's thought summaries.
pub fn delta(data: &str) -> Result<String, ProviderError> {
    let Ok(v) = serde_json::from_str::<Value>(data) else {
        return Ok(String::new());
    };
    if v.get("error").is_some_and(|e| !e.is_null()) {
        return Err(ProviderError::new(ErrorKind::Provider, "Provider error."));
    }
    Ok(text_of(&v))
}

fn text_of(v: &Value) -> String {
    v["candidates"][0]["content"]["parts"]
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .filter(|p| p["thought"] != Value::Bool(true))
                .map(|p| p["text"].as_str().unwrap_or(""))
                .collect()
        })
        .unwrap_or_default()
}

/// The error for a failed Gemini response.
pub async fn error_for(res: reqwest::Response) -> ProviderError {
    let status = res.status().as_u16();
    match status {
        // Gemini reports an invalid key as 400 (API_KEY_INVALID), not 401.
        401 | 403 => ProviderError::new(ErrorKind::Auth, "API key rejected."),
        400 => {
            let detail = res.text().await.unwrap_or_default();
            if detail.contains("API_KEY_INVALID") || detail.contains("API key not valid") {
                ProviderError::new(ErrorKind::Auth, "API key rejected.")
            } else {
                ProviderError::new(ErrorKind::Provider, "Provider rejected the request (400).")
            }
        }
        429 => ProviderError::new(
            ErrorKind::RateLimit,
            "Rate limit reached. Try again shortly.",
        ),
        413 => ProviderError::new(ErrorKind::TooLarge, "Text too large for the provider."),
        s => ProviderError::new(ErrorKind::Provider, &format!("Provider error ({s}).")),
    }
}

impl Gemini {
    async fn run(
        &self,
        key: &str,
        req: &CompletionRequest,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError> {
        let method = if on_delta.is_some() {
            "streamGenerateContent?alt=sse"
        } else {
            "generateContent"
        };
        let url = format!(
            "{}/{}:{}",
            self.base,
            self.model.replace(':', "%3A"),
            method
        );
        let res = self
            .client
            .post(url)
            .header("x-goog-api-key", key)
            .json(&json!({
                "systemInstruction": { "parts": [{ "text": req.system }] },
                "contents": contents(req),
                "generationConfig": { "maxOutputTokens": crate::max_tokens(req) },
            }))
            .send()
            .await
            .map_err(|_| {
                ProviderError::new(ErrorKind::Network, "Network error. Check your connection.")
            })?;
        if !res.status().is_success() {
            return Err(error_for(res).await);
        }
        let text = match on_delta {
            Some(cb) => stream_text(res, Mode::Sse, delta, cb).await?,
            None => {
                let v: Value = res.json().await.map_err(|_| {
                    ProviderError::new(ErrorKind::Provider, "Empty response from provider.")
                })?;
                text_of(&v)
            }
        };
        if text.is_empty() {
            return Err(ProviderError::new(
                ErrorKind::Provider,
                "Empty response from provider.",
            ));
        }
        Ok(text)
    }
}

#[async_trait]
impl Provider for Gemini {
    fn id(&self) -> &str {
        "gemini"
    }

    async fn complete(
        &self,
        req: &CompletionRequest,
        cancel: &CancellationToken,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError> {
        let Some(key) = self.api_key.as_deref().filter(|k| !k.is_empty()) else {
            return Err(ProviderError::new(
                ErrorKind::NoKey,
                "No API key set. Add one in Settings.",
            ));
        };
        if req.text.encode_utf16().count() > MAX_INPUT_CHARS {
            return Err(ProviderError::new(
                ErrorKind::TooLarge,
                &format!("Text too long (max {MAX_INPUT_CHARS} characters)."),
            ));
        }
        tokio::select! {
            _ = cancel.cancelled() => Err(ProviderError::new(ErrorKind::Cancelled, "Cancelled.")),
            _ = tokio::time::sleep(crate::timeout_for(req, TIMEOUT)) => Err(ProviderError::new(ErrorKind::Timeout, "The request timed out.")),
            r = self.run(key, req, on_delta) => r,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::complete;
    use crate::testutil::serve;

    fn req() -> CompletionRequest {
        CompletionRequest {
            action_id: "translate".into(),
            text: "hi".into(),
            target_language: "English".into(),
            system: "s".into(),
            prompt: "p".into(),
            ..Default::default()
        }
    }

    #[test]
    fn delta_drops_thoughts_and_junk() {
        let d = r#"{"candidates":[{"content":{"parts":[{"text":"hmm","thought":true},{"text":"Hello"}]}}]}"#;
        assert_eq!(delta(d).unwrap(), "Hello");
        assert_eq!(delta("not json").unwrap(), "");
        assert_eq!(
            delta(r#"{"error":{"code":500}}"#).unwrap_err().kind,
            ErrorKind::Provider
        );
    }

    #[tokio::test]
    async fn streams_text_split_mid_event_and_mid_character() {
        let ev = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Bonjour \"}]}}]}\n\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"\u{645}\u{631}\u{62d}\u{628}\u{627}\"}]}}]}\n\n";
        let split = ev.find('\u{645}').unwrap() + 1; // inside the first Arabic letter
        let base = serve("200 OK", ev.as_bytes().to_vec(), split).await;
        let g = Gemini::with_base(Some("k".into()), "m", &base);
        let mut seen = vec![];
        let mut cb = |t: &str| seen.push(t.to_string());
        let out = complete(&g, &req(), &CancellationToken::new(), Some(&mut cb))
            .await
            .unwrap();
        assert_eq!(out, "Bonjour \u{645}\u{631}\u{62d}\u{628}\u{627}");
        assert_eq!(seen.first().unwrap(), "Bonjour ");
        assert_eq!(
            seen.last().unwrap(),
            "Bonjour \u{645}\u{631}\u{62d}\u{628}\u{627}"
        );
    }

    #[tokio::test]
    async fn no_key_and_too_long_are_refused_before_any_request() {
        let g = Gemini::with_base(None, "m", "http://127.0.0.1:1");
        assert_eq!(
            g.complete(&req(), &CancellationToken::new(), None)
                .await
                .unwrap_err()
                .kind,
            ErrorKind::NoKey
        );
        let g = Gemini::with_base(Some("k".into()), "m", "http://127.0.0.1:1");
        let mut r = req();
        r.text = "a".repeat(20_001);
        assert_eq!(
            g.complete(&r, &CancellationToken::new(), None)
                .await
                .unwrap_err()
                .kind,
            ErrorKind::TooLarge
        );
    }

    #[tokio::test]
    async fn http_errors_map_like_orbit() {
        for (status, body, kind) in [
            ("403 Forbidden", "", ErrorKind::Auth),
            ("400 Bad Request", "API_KEY_INVALID", ErrorKind::Auth),
            ("400 Bad Request", "other", ErrorKind::Provider),
            ("429 Too Many Requests", "", ErrorKind::RateLimit),
            ("413 Payload Too Large", "", ErrorKind::TooLarge),
            ("500 Internal Server Error", "", ErrorKind::Provider),
        ] {
            let base = serve(status, body.as_bytes().to_vec(), 0).await;
            let g = Gemini::with_base(Some("k".into()), "m", &base);
            let e = g
                .complete(&req(), &CancellationToken::new(), None)
                .await
                .unwrap_err();
            assert_eq!(e.kind, kind, "{status} {body}");
        }
    }

    #[tokio::test]
    async fn cancel_wins() {
        let base = serve("200 OK", vec![], 0).await;
        let g = Gemini::with_base(Some("k".into()), "m", &base);
        let c = CancellationToken::new();
        c.cancel();
        assert_eq!(
            g.complete(&req(), &c, None).await.unwrap_err().kind,
            ErrorKind::Cancelled
        );
    }

    #[tokio::test]
    async fn stream_failure_retries_once_without_streaming() {
        // Streaming path gets a body with no text (Provider error); the retry then reads the same server, also empty, and fails the same way.
        let base = serve("200 OK", b"data: {}\n\n".to_vec(), 0).await;
        let g = Gemini::with_base(Some("k".into()), "m", &base);
        let mut cb = |_: &str| {};
        let e = complete(&g, &req(), &CancellationToken::new(), Some(&mut cb))
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Provider);
    }
}
