//! Optional language-model help for file requests the parser cannot read (Orbit Find, off by default).
//! The ONLY thing sent is the user's own words, bounded to 400 characters, plus a fixed instruction. No file name, path or
//! text from a file can reach this function: its input is a `&str` typed or spoken by the user. The answer is validated
//! by `orbit_find::query::from_llm_json`; anything unexpected is ignored and the deterministic reading stays.
use crate::pipeline::{build_provider, Shared};
use orbit_core::prompts::CompletionRequest;
use orbit_find::query::{from_llm_json, llm_user_message, Clock, Query, LLM_SYSTEM};
use orbit_providers::CancellationToken;
use std::time::Duration;

pub async fn interpret(shared: &Shared, user_words: &str, clock: &Clock) -> Option<Query> {
    let cfg = shared.store.load_settings();
    let provider = build_provider(&shared.store, cfg.provider, &cfg.model).ok()?;
    let words = llm_user_message(user_words);
    let req = CompletionRequest {
        action_id: "find-query".into(),
        text: words.clone(),
        target_language: "English".into(),
        system: LLM_SYSTEM.into(),
        prompt: words,
        ..Default::default()
    };
    let cancel = CancellationToken::new();
    match tokio::time::timeout(
        Duration::from_secs(8),
        provider.complete(&req, &cancel, None),
    )
    .await
    {
        Ok(Ok(answer)) => from_llm_json(&answer, clock, user_words),
        _ => {
            cancel.cancel();
            None
        }
    }
}
