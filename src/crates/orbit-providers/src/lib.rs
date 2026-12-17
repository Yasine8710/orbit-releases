//! AI providers: one trait, one adapter per provider. Ported from Orbit 0.0.18 `providers/`.
use async_trait::async_trait;
use orbit_core::prompts::CompletionRequest;
pub use tokio_util::sync::CancellationToken;

pub mod anthropic;
pub mod gemini;
pub mod ollama;
pub mod openai;
pub mod stream;
pub mod stt;
#[cfg(test)]
pub(crate) mod testutil;
pub mod tts;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Auth,
    RateLimit,
    Network,
    Timeout,
    TooLarge,
    Provider,
    Cancelled,
    NoKey,
    /// The chosen Ollama model is not on this PC yet.
    NoModel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderError {
    pub kind: ErrorKind,
    pub message: String,
}

impl ProviderError {
    pub fn new(kind: ErrorKind, message: &str) -> Self {
        ProviderError {
            kind,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProviderError {}

/// One client for Gemini's answers and voices, so an open connection is used again (a new one costs about 0.3 s).
pub fn shared_client() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(reqwest::Client::new)
}

pub type OnDelta<'a> = &'a mut (dyn FnMut(&str) + Send);

#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> &str;
    /// With `on_delta` the answer is streamed: each new piece of text is passed on as it arrives.
    /// Always resolves with the whole text.
    async fn complete(
        &self,
        req: &CompletionRequest,
        cancel: &CancellationToken,
        on_delta: Option<OnDelta<'_>>,
    ) -> Result<String, ProviderError>;
}

/// With `on_partial` the answer is streamed and `on_partial` gets the text so far. If streaming itself fails
/// (not cancel, key, limit or size problems, which a retry cannot fix) it retries once without streaming.
pub async fn complete(
    provider: &dyn Provider,
    req: &CompletionRequest,
    cancel: &CancellationToken,
    on_partial: Option<&mut (dyn FnMut(&str) + Send)>,
) -> Result<String, ProviderError> {
    let Some(on_partial) = on_partial else {
        return provider.complete(req, cancel, None).await;
    };
    let mut so_far = String::new();
    let mut forward = |d: &str| {
        so_far.push_str(d);
        on_partial(&so_far);
    };
    match provider.complete(req, cancel, Some(&mut forward)).await {
        Err(e)
            if !cancel.is_cancelled()
                && matches!(e.kind, ErrorKind::Provider | ErrorKind::Network) =>
        {
            provider.complete(req, cancel, None).await
        }
        r => r,
    }
}

/// Races a request against cancellation and a time limit, as the AbortSignal pair did in Orbit.
pub(crate) async fn guarded(
    cancel: &CancellationToken,
    limit: std::time::Duration,
    timeout_msg: &str,
    work: impl std::future::Future<Output = Result<String, ProviderError>>,
) -> Result<String, ProviderError> {
    tokio::select! {
        _ = cancel.cancelled() => Err(ProviderError::new(ErrorKind::Cancelled, "Cancelled.")),
        _ = tokio::time::sleep(limit) => Err(ProviderError::new(ErrorKind::Timeout, timeout_msg)),
        r = work => r,
    }
}

/// The error for a failed Anthropic or OpenAI response.
pub(crate) fn http_error(status: u16) -> ProviderError {
    match status {
        401 | 403 => ProviderError::new(ErrorKind::Auth, "API key rejected."),
        429 => ProviderError::new(
            ErrorKind::RateLimit,
            "Rate limit reached. Try again shortly.",
        ),
        413 => ProviderError::new(ErrorKind::TooLarge, "Text too large for the provider."),
        s => ProviderError::new(ErrorKind::Provider, &format!("Provider error ({s}).")),
    }
}

pub(crate) const MAX_INPUT_CHARS: usize = 20_000;

pub(crate) fn check_input(req: &CompletionRequest) -> Result<(), ProviderError> {
    if req.text.encode_utf16().count() > MAX_INPUT_CHARS {
        return Err(ProviderError::new(
            ErrorKind::TooLarge,
            &format!("Text too long (max {MAX_INPUT_CHARS} characters)."),
        ));
    }
    Ok(())
}

pub(crate) fn net_error() -> ProviderError {
    ProviderError::new(ErrorKind::Network, "Network error. Check your connection.")
}

pub(crate) fn no_key() -> ProviderError {
    ProviderError::new(ErrorKind::NoKey, "No API key set. Add one in Settings.")
}

pub(crate) fn timeout_for(
    req: &CompletionRequest,
    normal: std::time::Duration,
) -> std::time::Duration {
    if req.messages.is_some() {
        normal.max(std::time::Duration::from_secs(
            orbit_core::chat::CHAT_TIMEOUT_SECS,
        ))
    } else {
        normal
    }
}

pub(crate) fn max_tokens(req: &CompletionRequest) -> u32 {
    if req.messages.is_some() {
        orbit_core::chat::CHAT_MAX_TOKENS
    } else {
        1024
    }
}
