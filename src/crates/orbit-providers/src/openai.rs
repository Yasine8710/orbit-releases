use crate::stream::{stream_text, Mode};
use crate::{
    check_input, guarded, http_error, net_error, no_key, CancellationToken, ErrorKind, OnDelta,
    Provider, ProviderError,
};
use async_trait::async_trait;
use orbit_core::chat::{message_parts, ChatMessage, Role};
use orbit_core::prompts::CompletionRequest;
use serde_json::{json, Value};
use std::time::Duration;

pub const URL: &str = "https://api.openai.com/v1/chat/completions";
const TIMEOUT: Duration = Duration::from_secs(30);
/// Local models can take a while, especially on first load (same limit as Ollama).
const COMPAT_TIMEOUT: Duration = Duration::from_secs(120);

pub struct OpenAi {
    pub api_key: Option<String>,
    pub model: String,
    pub url: String,
    /// Any OpenAI-compatible server (Custom provider): key optional, `max_tokens`, long timeout.
    compat: bool,
    client: reqwest::Client,
}

impl OpenAi {
    pub fn new(api_key: Option<String>, model: &str) -> Self {
        Self::with_url(api_key, model, URL)
    }

    pub fn with_url(api_key: Option<String>, model: &str, url: &str) -> Self {
        OpenAi {
            api_key,
            model: model.into(),
            url: url.into(),
            compat: false,
            client: reqwest::Client::new(),
        }
    }

    /// A server that speaks OpenAI's chat completions (LM Studio, llama.cpp, vLLM, Ollama's `/v1`, OpenRouter), at
    /// `base` such as `http://localhost:1234/v1`.
    pub fn compatible(base: &str, api_key: Option<String>, model: &str) -> Self {
        let url = format!("{}/chat/completions", base.trim_end_matches('/'));
        OpenAi {
            compat: true,
            ..Self::with_url(api_key, model, &url)
        }
    }

    async fn run(
        &self,
        key: Option<&str>,
        req: &CompletionRequest,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError> {
        // Older compatible servers only know `max_tokens`; OpenAI's newer models want `max_completion_tokens`.
        let limit_field = if self.compat {
            "max_tokens"
        } else {
            "max_completion_tokens"
        };
        let mut body = json!({
            "model": self.model,
            "messages": messages(req),
        });
        body[limit_field] = json!(crate::max_tokens(req));
        // GPT-6 reasons at "medium" unless told otherwise: slower, and the thinking eats the token limit (an empty answer).
        // shortcut: only the gpt-6 family is known to take "none" (gpt-5 takes "minimal", o-series "low"); widen when the default moves.
        if !self.compat && self.model.starts_with("gpt-6") {
            body["reasoning_effort"] = json!("none");
        }
        if on_delta.is_some() {
            body["stream"] = json!(true);
        }
        let mut call = self.client.post(&self.url).json(&body);
        if let Some(k) = key {
            call = call.bearer_auth(k);
        }
        let res = call.send().await.map_err(|_| {
            if self.compat {
                unreachable_server()
            } else {
                net_error()
            }
        })?;
        if !res.status().is_success() {
            return Err(http_error(res.status().as_u16()));
        }
        let text = match on_delta {
            Some(cb) => stream_text(res, Mode::Sse, delta, cb).await?,
            None => {
                let v: Value = res.json().await.map_err(|_| {
                    ProviderError::new(ErrorKind::Provider, "Empty response from provider.")
                })?;
                v["choices"][0]["message"]["content"]
                    .as_str()
                    .unwrap_or("")
                    .to_string()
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

/// One message in OpenAI's shape: plain text, or a list of parts when files are attached.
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
    let mut content: Vec<Value> = vec![];
    if !p.text.is_empty() {
        content.push(json!({ "type": "text", "text": p.text }));
    }
    for a in &p.images {
        content.push(json!({ "type": "image_url", "image_url": { "url": format!("data:{};base64,{}", a.mime, a.data) } }));
    }
    for a in &p.pdfs {
        content.push(json!({ "type": "file", "file": { "filename": a.name, "file_data": format!("data:{};base64,{}", a.mime, a.data) } }));
    }
    json!({ "role": role, "content": content })
}

fn messages(req: &CompletionRequest) -> Value {
    let mut v = vec![json!({ "role": "system", "content": req.system })];
    match &req.messages {
        Some(ms) => v.extend(ms.iter().map(message)),
        None => v.push(json!({ "role": "user", "content": req.prompt })),
    }
    Value::Array(v)
}

/// Text of one streamed chunk; the closing `[DONE]` marker is not JSON and yields nothing.
pub fn delta(data: &str) -> Result<String, ProviderError> {
    let Ok(c) = serde_json::from_str::<Value>(data) else {
        return Ok(String::new());
    };
    if c.get("error").is_some_and(|e| !e.is_null()) {
        return Err(ProviderError::new(ErrorKind::Provider, "Provider error."));
    }
    Ok(c["choices"][0]["delta"]["content"]
        .as_str()
        .unwrap_or("")
        .to_string())
}

fn unreachable_server() -> ProviderError {
    ProviderError::new(
        ErrorKind::Network,
        "Could not reach the server at that address.",
    )
}

fn no_model_list() -> ProviderError {
    ProviderError::new(
        ErrorKind::Provider,
        "That server did not return a model list.",
    )
}

/// The model ids a compatible server offers (`GET {base}/models`), sorted and unique, at most 1000 (OpenRouter alone
/// lists several hundred).
pub async fn list_models(base: &str, api_key: Option<&str>) -> Result<Vec<String>, ProviderError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| net_error())?;
    let mut call = client.get(format!("{}/models", base.trim_end_matches('/')));
    if let Some(k) = api_key.filter(|k| !k.is_empty()) {
        call = call.bearer_auth(k);
    }
    let res = call.send().await.map_err(|_| unreachable_server())?;
    if !res.status().is_success() {
        return Err(http_error(res.status().as_u16()));
    }
    let v: Value = res.json().await.map_err(|_| no_model_list())?;
    let mut ids: Vec<String> = v["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m["id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    ids.truncate(1000);
    if ids.is_empty() {
        return Err(no_model_list());
    }
    Ok(ids)
}

#[async_trait]
impl Provider for OpenAi {
    fn id(&self) -> &str {
        if self.compat {
            "custom"
        } else {
            "openai"
        }
    }

    async fn complete(
        &self,
        req: &CompletionRequest,
        cancel: &CancellationToken,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError> {
        let key = self.api_key.as_deref().filter(|k| !k.is_empty());
        if key.is_none() && !self.compat {
            return Err(no_key());
        }
        check_input(req)?;
        let limit = if self.compat { COMPAT_TIMEOUT } else { TIMEOUT };
        guarded(
            cancel,
            crate::timeout_for(req, limit),
            "The request timed out.",
            self.run(key, req, on_delta),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::complete;
    use crate::testutil::serve;
    use crate::testutil::serve_capture;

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
    fn delta_handles_done_null_and_errors() {
        assert_eq!(
            delta(r#"{"choices":[{"delta":{"content":"Hi"}}]}"#).unwrap(),
            "Hi"
        );
        assert_eq!(
            delta(r#"{"choices":[{"delta":{"content":null}}]}"#).unwrap(),
            ""
        );
        assert_eq!(delta("[DONE]").unwrap(), "");
        assert_eq!(
            delta(r#"{"error":{"message":"x"}}"#).unwrap_err().kind,
            ErrorKind::Provider
        );
    }

    #[tokio::test]
    async fn streams_and_stops_at_done() {
        let ev = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\ndata: [DONE]\n\n";
        let base = serve("200 OK", ev.as_bytes().to_vec(), 33).await;
        let o = OpenAi::with_url(Some("k".into()), "m", &base);
        let mut seen = vec![];
        let mut cb = |t: &str| seen.push(t.to_string());
        assert_eq!(
            complete(&o, &req(), &CancellationToken::new(), Some(&mut cb))
                .await
                .unwrap(),
            "Hello"
        );
        assert_eq!(seen, vec!["Hel", "Hello"]);
    }

    #[tokio::test]
    async fn non_streaming_reads_the_first_choice() {
        let base = serve(
            "200 OK",
            br#"{"choices":[{"message":{"content":"Yes"}}]}"#.to_vec(),
            0,
        )
        .await;
        let o = OpenAi::with_url(Some("k".into()), "m", &base);
        assert_eq!(
            o.complete(&req(), &CancellationToken::new(), None)
                .await
                .unwrap(),
            "Yes"
        );
    }

    #[tokio::test]
    async fn errors_map_like_orbit() {
        for (status, kind) in [
            ("403 Forbidden", ErrorKind::Auth),
            ("429 Too Many Requests", ErrorKind::RateLimit),
            ("413 Payload Too Large", ErrorKind::TooLarge),
            ("502 Bad Gateway", ErrorKind::Provider),
        ] {
            let base = serve(status, vec![], 0).await;
            let o = OpenAi::with_url(Some("k".into()), "m", &base);
            assert_eq!(
                o.complete(&req(), &CancellationToken::new(), None)
                    .await
                    .unwrap_err()
                    .kind,
                kind,
                "{status}"
            );
        }
    }

    const SSE: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\ndata: [DONE]\n\n";

    #[tokio::test]
    async fn gpt6_answers_without_reasoning_older_models_get_no_effort_field() {
        for (model, effort) in [("gpt-6-luna", true), ("gpt-4o-mini", false)] {
            let (base, seen) = serve_capture("200 OK", SSE.as_bytes().to_vec()).await;
            let o = OpenAi::with_url(
                Some("k".into()),
                model,
                &format!("{base}/v1/chat/completions"),
            );
            let mut cb = |_: &str| {};
            complete(&o, &req(), &CancellationToken::new(), Some(&mut cb))
                .await
                .unwrap();
            let r = seen.lock().unwrap()[0].clone();
            assert_eq!(r.contains("\"reasoning_effort\":\"none\""), effort, "{r}");
            assert!(r.contains("max_completion_tokens"), "{r}");
        }
    }

    #[tokio::test]
    async fn compatible_needs_no_key_and_sends_max_tokens() {
        let (base, seen) = serve_capture("200 OK", SSE.as_bytes().to_vec()).await;
        let o = OpenAi::compatible(&format!("{base}/v1/"), None, "org/model");
        let mut cb = |_: &str| {};
        let out = complete(&o, &req(), &CancellationToken::new(), Some(&mut cb))
            .await
            .unwrap();
        assert_eq!(out, "Hello");
        assert_eq!(o.id(), "custom");
        let r = seen.lock().unwrap()[0].clone();
        assert!(r.starts_with("POST /v1/chat/completions "), "{r}");
        assert!(!r.to_ascii_lowercase().contains("authorization:"), "{r}");
        assert!(r.contains("\"max_tokens\":"), "{r}");
        assert!(!r.contains("max_completion_tokens"), "{r}");
        assert!(r.contains("\"model\":\"org/model\""), "{r}");
    }

    #[tokio::test]
    async fn compatible_skips_keep_alive_comments() {
        // OpenRouter sends `: OPENROUTER PROCESSING` comment lines while a model warms up.
        let ev = format!(": OPENROUTER PROCESSING\n\n: OPENROUTER PROCESSING\n\n{SSE}");
        let (base, _) = serve_capture("200 OK", ev.into_bytes()).await;
        let o = OpenAi::compatible(
            &format!("{base}/api/v1"),
            Some("sk-or-test".into()),
            "~anthropic/claude-sonnet-latest",
        );
        let mut cb = |_: &str| {};
        let out = complete(&o, &req(), &CancellationToken::new(), Some(&mut cb))
            .await
            .unwrap();
        assert_eq!(out, "Hello");
    }

    #[tokio::test]
    async fn compatible_sends_the_key_when_one_is_set() {
        let (base, seen) = serve_capture(
            "200 OK",
            br#"{"choices":[{"message":{"content":"ok"}}]}"#.to_vec(),
        )
        .await;
        let o = OpenAi::compatible(&format!("{base}/v1"), Some("sk-local-123".into()), "m");
        o.complete(&req(), &CancellationToken::new(), None)
            .await
            .unwrap();
        assert!(seen.lock().unwrap()[0]
            .to_ascii_lowercase()
            .contains("authorization: bearer sk-local-123"));
    }

    #[tokio::test]
    async fn openai_itself_still_needs_a_key() {
        let o = OpenAi::new(None, "m");
        let e = o
            .complete(&req(), &CancellationToken::new(), None)
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::NoKey);
    }

    #[tokio::test]
    async fn unreachable_server_says_so() {
        let o = OpenAi::compatible("http://127.0.0.1:1/v1", None, "m");
        let e = o
            .complete(&req(), &CancellationToken::new(), None)
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Network);
        assert_eq!(e.message, "Could not reach the server at that address.");
    }

    #[tokio::test]
    async fn list_models_reads_sorted_unique_ids() {
        let (base, seen) = serve_capture(
            "200 OK",
            br#"{"object":"list","data":[{"id":"b"},{"id":"a/x"},{"id":"b"}]}"#.to_vec(),
        )
        .await;
        let m = list_models(&format!("{base}/v1"), Some("k-123456"))
            .await
            .unwrap();
        assert_eq!(m, vec!["a/x".to_string(), "b".to_string()]);
        let r = seen.lock().unwrap()[0].clone();
        assert!(r.starts_with("GET /v1/models "), "{r}");
        assert!(r
            .to_ascii_lowercase()
            .contains("authorization: bearer k-123456"));
    }

    #[tokio::test]
    async fn list_models_errors_are_readable() {
        let (base, _) = serve_capture("401 Unauthorized", vec![]).await;
        assert_eq!(
            list_models(&base, None).await.unwrap_err().kind,
            ErrorKind::Auth
        );
        let (base, _) = serve_capture("200 OK", br#"{"x":1}"#.to_vec()).await;
        assert_eq!(
            list_models(&base, None).await.unwrap_err().message,
            "That server did not return a model list."
        );
        assert_eq!(
            list_models("http://127.0.0.1:1", None)
                .await
                .unwrap_err()
                .kind,
            ErrorKind::Network
        );
    }
}
