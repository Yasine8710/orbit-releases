//! Speech to text with Gemini: the recording goes out as inline base64 WAV in one request (no streaming, nothing stored).
//! Ported from `stt-gemini.ts`. Never logs the audio, the transcript or the key.
use crate::gemini::{error_for, BASE};
use crate::{guarded, CancellationToken, ErrorKind, ProviderError};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(30);
pub const MAX_TRANSCRIPT_CHARS: usize = 2000;
const NO_SPEECH: &str = "[no speech]";

fn prompt() -> String {
    format!("Transcribe the speech in this audio exactly as spoken, in the language it is spoken in. Reply with the transcript only. If there is no intelligible speech, reply with exactly {NO_SPEECH}")
}

pub fn transcript_body(wav: &[u8]) -> Value {
    json!({
        "contents": [{ "role": "user", "parts": [{ "text": prompt() }, { "inlineData": { "mimeType": "audio/wav", "data": B64.encode(wav) } }] }],
        "generationConfig": { "maxOutputTokens": 1024, "temperature": 0 },
    })
}

/// The transcript in a generateContent reply, or "" when there was no speech.
pub fn parse_transcript(body: &Value) -> String {
    static R: OnceLock<(Regex, Regex)> = OnceLock::new();
    let (marker, tag) = R.get_or_init(|| {
        (
            Regex::new(r"(?i)^\[?\s*no speech\s*\]?\.?$").unwrap(),
            Regex::new(r"^[\[<(][^\]>)]{1,30}[\]>)]\.?$").unwrap(),
        )
    });
    let text: String = body["candidates"][0]["content"]["parts"]
        .as_array()
        .map(|ps| {
            ps.iter()
                .filter(|p| p["thought"] != Value::Bool(true))
                .map(|p| p["text"].as_str().unwrap_or(""))
                .collect()
        })
        .unwrap_or_default();
    let text = text.trim();
    // Gemini sometimes answers silence with a sound tag such as <noise> or [silence] instead of the marker we asked for.
    if text.is_empty() || marker.is_match(text) || tag.is_match(text) {
        return String::new();
    }
    text.chars().take(MAX_TRANSCRIPT_CHARS).collect()
}

pub async fn transcribe(
    client: &reqwest::Client,
    base: &str,
    model: &str,
    wav: &[u8],
    api_key: Option<&str>,
    cancel: &CancellationToken,
) -> Result<String, ProviderError> {
    let Some(key) = api_key.filter(|k| !k.is_empty()) else {
        return Err(ProviderError::new(
            ErrorKind::NoKey,
            "No API key set. Add one in Settings.",
        ));
    };
    let work = async {
        let res = client
            .post(format!(
                "{base}/{}:generateContent",
                model.replace(':', "%3A")
            ))
            .header("x-goog-api-key", key)
            .json(&transcript_body(wav))
            .send()
            .await
            .map_err(|_| {
                ProviderError::new(ErrorKind::Network, "Network error. Check your connection.")
            })?;
        if !res.status().is_success() {
            return Err(error_for(res).await);
        }
        Ok(parse_transcript(
            &res.json::<Value>().await.unwrap_or(Value::Null),
        ))
    };
    guarded(cancel, TIMEOUT, "The request timed out.", work).await
}

/// The same call against the real endpoint.
pub async fn transcribe_gemini(
    client: &reqwest::Client,
    model: &str,
    wav: &[u8],
    api_key: Option<&str>,
    cancel: &CancellationToken,
) -> Result<String, ProviderError> {
    transcribe(client, BASE, model, wav, api_key, cancel).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::serve;

    fn reply(text: &str) -> Value {
        json!({"candidates":[{"content":{"parts":[{"text":text}]}}]})
    }

    #[test]
    fn transcripts_are_trimmed_and_capped() {
        assert_eq!(parse_transcript(&reply("  hello there ")), "hello there");
        assert_eq!(parse_transcript(&reply(&"a".repeat(5000))).len(), 2000);
    }

    #[test]
    fn silence_markers_and_sound_tags_mean_no_speech() {
        for t in [
            "[no speech]",
            "No speech",
            "[ no speech ].",
            "<noise>",
            "[silence]",
            "(music)",
            "",
        ] {
            assert_eq!(parse_transcript(&reply(t)), "", "{t:?}");
        }
        assert_eq!(
            parse_transcript(&reply("I said [no speech] today")),
            "I said [no speech] today"
        );
        assert_eq!(parse_transcript(&json!({})), "");
    }

    #[test]
    fn thought_parts_are_ignored() {
        let v = json!({"candidates":[{"content":{"parts":[{"text":"thinking","thought":true},{"text":"hello"}]}}]});
        assert_eq!(parse_transcript(&v), "hello");
    }

    #[test]
    fn the_request_carries_the_audio_inline() {
        let b = transcript_body(&[1, 2, 3]);
        assert_eq!(
            b["contents"][0]["parts"][1]["inlineData"]["mimeType"],
            "audio/wav"
        );
        assert_eq!(b["contents"][0]["parts"][1]["inlineData"]["data"], "AQID");
        assert_eq!(b["generationConfig"]["temperature"], 0);
        assert!(b["contents"][0]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .ends_with("[no speech]"));
    }

    #[tokio::test]
    async fn transcribes_over_http_and_maps_errors() {
        let c = reqwest::Client::new();
        let base = serve("200 OK", reply("bonjour").to_string().into_bytes(), 0).await;
        assert_eq!(
            transcribe(
                &c,
                &base,
                "m",
                &[0; 4],
                Some("k"),
                &CancellationToken::new()
            )
            .await
            .unwrap(),
            "bonjour"
        );
        let base = serve("403 Forbidden", vec![], 0).await;
        assert_eq!(
            transcribe(
                &c,
                &base,
                "m",
                &[0; 4],
                Some("k"),
                &CancellationToken::new()
            )
            .await
            .unwrap_err()
            .kind,
            ErrorKind::Auth
        );
        assert_eq!(
            transcribe(
                &c,
                "http://127.0.0.1:1",
                "m",
                &[0; 4],
                None,
                &CancellationToken::new()
            )
            .await
            .unwrap_err()
            .kind,
            ErrorKind::NoKey
        );
    }
}
