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

pub const URL: &str = "https://api.anthropic.com/v1/messages";
const TIMEOUT: Duration = Duration::from_secs(30);

pub struct Anthropic {
    pub api_key: Option<String>,
    pub model: String,
    pub url: String,
    client: reqwest::Client,
}

impl Anthropic {
    pub fn new(api_key: Option<String>, model: &str) -> Self {
        Self::with_url(api_key, model, URL)
    }

    pub fn with_url(api_key: Option<String>, model: &str, url: &str) -> Self {
        Anthropic {
            api_key,
            model: model.into(),
            url: url.into(),
            client: reqwest::Client::new(),
        }
    }

    async fn run(
        &self,
        key: &str,
        req: &CompletionRequest,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError> {
        let mut body = json!({
            "model": self.model,
            "max_tokens": crate::max_tokens(req),
            "system": req.system,
            "messages": messages(req),
        });
        if on_delta.is_some() {
            body["stream"] = json!(true);
        }
        let res = self
            .client
            .post(&self.url)
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
            .map_err(|_| net_error())?;
        if !res.status().is_success() {
            return Err(http_error(res.status().as_u16()));
        }
        let text = match on_delta {
            Some(cb) => stream_text(res, Mode::Sse, delta, cb).await?,
            None => {
                let v: Value = res.json().await.map_err(|_| {
                    ProviderError::new(ErrorKind::Provider, "Empty response from provider.")
                })?;
                v["content"]
                    .as_array()
                    .map(|b| {
                        b.iter()
                            .filter(|c| c["type"] == "text")
                            .map(|c| c["text"].as_str().unwrap_or(""))
                            .collect::<String>()
                    })
                    .unwrap_or_default()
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

/// One message in Anthropic's shape: plain text, or content blocks when files are attached.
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
    for a in &p.images {
        content.push(json!({ "type": "image", "source": { "type": "base64", "media_type": a.mime, "data": a.data } }));
    }
    for a in &p.pdfs {
        content.push(json!({ "type": "document", "source": { "type": "base64", "media_type": a.mime, "data": a.data } }));
    }
    if !p.text.is_empty() {
        content.push(json!({ "type": "text", "text": p.text }));
    }
    json!({ "role": role, "content": content })
}

fn messages(req: &CompletionRequest) -> Value {
    match &req.messages {
        Some(ms) => Value::Array(ms.iter().map(message).collect()),
        None => json!([{ "role": "user", "content": req.prompt }]),
    }
}

/// Text of one streamed event; only `content_block_delta` carries any.
pub fn delta(data: &str) -> Result<String, ProviderError> {
    let Ok(e) = serde_json::from_str::<Value>(data) else {
        return Ok(String::new());
    };
    if e["type"] == "error" {
        return Err(ProviderError::new(ErrorKind::Provider, "Provider error."));
    }
    if e["type"] == "content_block_delta" && e["delta"]["type"] == "text_delta" {
        return Ok(e["delta"]["text"].as_str().unwrap_or("").to_string());
    }
    Ok(String::new())
}

#[async_trait]
impl Provider for Anthropic {
    fn id(&self) -> &str {
        "anthropic"
    }

    async fn complete(
        &self,
        req: &CompletionRequest,
        cancel: &CancellationToken,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError> {
        let Some(key) = self.api_key.as_deref().filter(|k| !k.is_empty()) else {
            return Err(no_key());
        };
        check_input(req)?;
        guarded(
            cancel,
            crate::timeout_for(req, TIMEOUT),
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
    fn delta_reads_only_text_deltas() {
        assert_eq!(
            delta(r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}"#)
                .unwrap(),
            "Hi"
        );
        assert_eq!(delta(r#"{"type":"message_start"}"#).unwrap(), "");
        assert_eq!(
            delta(r#"{"type":"content_block_delta","delta":{"type":"input_json_delta"}}"#).unwrap(),
            ""
        );
        assert_eq!(delta("event: ping").unwrap(), "");
        assert_eq!(
            delta(r#"{"type":"error"}"#).unwrap_err().kind,
            ErrorKind::Provider
        );
    }

    #[tokio::test]
    async fn streams_events() {
        let ev = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hel\"}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"lo\"}}\n\n";
        let base = serve("200 OK", ev.as_bytes().to_vec(), 40).await;
        let a = Anthropic::with_url(Some("k".into()), "m", &base);
        let mut cb = |_: &str| {};
        assert_eq!(
            complete(&a, &req(), &CancellationToken::new(), Some(&mut cb))
                .await
                .unwrap(),
            "Hello"
        );
    }

    #[tokio::test]
    async fn non_streaming_joins_text_blocks() {
        let body = br#"{"content":[{"type":"text","text":"A"},{"type":"tool_use"},{"type":"text","text":"B"}]}"#.to_vec();
        let base = serve("200 OK", body, 0).await;
        let a = Anthropic::with_url(Some("k".into()), "m", &base);
        assert_eq!(
            a.complete(&req(), &CancellationToken::new(), None)
                .await
                .unwrap(),
            "AB"
        );
    }

    #[tokio::test]
    async fn errors_map_like_orbit() {
        for (status, kind) in [
            ("401 Unauthorized", ErrorKind::Auth),
            ("429 Too Many Requests", ErrorKind::RateLimit),
            ("413 Payload Too Large", ErrorKind::TooLarge),
            ("500 Internal Server Error", ErrorKind::Provider),
        ] {
            let base = serve(status, vec![], 0).await;
            let a = Anthropic::with_url(Some("k".into()), "m", &base);
            assert_eq!(
                a.complete(&req(), &CancellationToken::new(), None)
                    .await
                    .unwrap_err()
                    .kind,
                kind,
                "{status}"
            );
        }
        let a = Anthropic::with_url(None, "m", "http://127.0.0.1:1");
        assert_eq!(
            a.complete(&req(), &CancellationToken::new(), None)
                .await
                .unwrap_err()
                .kind,
            ErrorKind::NoKey
        );
    }
}
