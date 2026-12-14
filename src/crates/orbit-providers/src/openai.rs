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

pub struct OpenAi {
    pub api_key: Option<String>,
    pub model: String,
    pub url: String,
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
            "max_completion_tokens": crate::max_tokens(req),
            "messages": messages(req),
        });
        if on_delta.is_some() {
            body["stream"] = json!(true);
        }
        let res = self
            .client
            .post(&self.url)
            .bearer_auth(key)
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

#[async_trait]
impl Provider for OpenAi {
    fn id(&self) -> &str {
        "openai"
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
}
