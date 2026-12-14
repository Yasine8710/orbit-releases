//! Text to speech: OpenAI and Gemini voices. Ported from `tts-openai.ts` and `tts-gemini.ts`.
//! The key stays in the main process; the audio goes to the chip page as bytes. Never logs the text or the key.
use crate::{CancellationToken, ErrorKind, ProviderError};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

pub const OPENAI_URL: &str = "https://api.openai.com/v1/audio/speech";
pub const OPENAI_MODEL: &str = "gpt-4o-mini-tts";
const OPENAI_TIMEOUT: Duration = Duration::from_secs(30);
/// The endpoint caps input per request (4096 chars); stay well under.
pub const OPENAI_CHUNK_MAX: usize = 800;
pub const OPENAI_DEFAULT_VOICE: &str = "marin";
pub const OPENAI_VOICES: [&str; 13] = [
    "marin", "cedar", "alloy", "ash", "ballad", "coral", "echo", "fable", "nova", "onyx", "sage",
    "shimmer", "verse",
];

pub const GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/models";
/// Newest first. A model the key cannot use (404/400 not found / not supported) falls through to the next one.
pub const GEMINI_MODELS: [&str; 3] = [
    "gemini-3.8-flash-tts",
    "gemini-3.1-flash-tts-preview",
    "gemini-2.5-flash-preview-tts",
];
const GEMINI_TIMEOUT: Duration = Duration::from_secs(45);
/// Gemini returns a whole clip per request, so the first piece is a sentence or two and later ones are longer because
/// they are fetched while the earlier ones play.
pub const GEMINI_CHUNK_PLAN: [usize; 3] = [110, 240, 420];
pub const GEMINI_DEFAULT_VOICE: &str = "Kore";
pub const GEMINI_VOICES: [&str; 30] = [
    "Zephyr",
    "Puck",
    "Charon",
    "Kore",
    "Fenrir",
    "Leda",
    "Orus",
    "Aoede",
    "Callirrhoe",
    "Autonoe",
    "Enceladus",
    "Iapetus",
    "Umbriel",
    "Algieba",
    "Despina",
    "Erinome",
    "Algenib",
    "Rasalgethi",
    "Laomedeia",
    "Achernar",
    "Alnilam",
    "Schedar",
    "Gacrux",
    "Pulcherrima",
    "Achird",
    "Zubenelgenubi",
    "Vindemiatrix",
    "Sadachbia",
    "Sadaltager",
    "Sulafat",
];

/// The Gemini model that last worked, so later requests skip the ones the key cannot use.
static WORKING_MODEL: AtomicUsize = AtomicUsize::new(0);

/// A saved voice may be a leftover Windows voice name; anything unknown falls back to the default.
pub fn resolve_openai_voice(voice: &str) -> &str {
    OPENAI_VOICES
        .iter()
        .find(|v| **v == voice)
        .copied()
        .unwrap_or(OPENAI_DEFAULT_VOICE)
}

pub fn resolve_gemini_voice(voice: &str) -> &str {
    GEMINI_VOICES
        .iter()
        .find(|v| **v == voice)
        .copied()
        .unwrap_or(GEMINI_DEFAULT_VOICE)
}

fn err(kind: ErrorKind, m: &str) -> ProviderError {
    ProviderError::new(kind, m)
}

fn net() -> ProviderError {
    err(ErrorKind::Network, "Network error. Check your connection.")
}

/// Wraps raw little-endian 16-bit mono PCM in a 44-byte RIFF/WAVE header.
pub fn pcm_to_wav(pcm: &[u8], rate: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity(44 + pcm.len());
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&((36 + pcm.len()) as u32).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    v.extend_from_slice(pcm);
    v
}

fn is_wav(b: &[u8]) -> bool {
    b.len() > 12 && &b[0..4] == b"RIFF"
}

fn rate_of(mime: &str) -> u32 {
    mime.split("rate=")
        .nth(1)
        .map(|r| {
            r.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
        .and_then(|r| r.parse().ok())
        .filter(|r| (1000..=999_999).contains(r))
        .unwrap_or(24000)
}

/// Audio bytes (mp3) for one chunk of text.
pub async fn synthesize_openai(
    client: &reqwest::Client,
    url: &str,
    text: &str,
    api_key: Option<&str>,
    voice: &str,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, ProviderError> {
    let Some(key) = api_key.filter(|k| !k.is_empty()) else {
        return Err(err(ErrorKind::NoKey, "No OpenAI key. Add one in Settings."));
    };
    let work = async {
        let res = client
            .post(url)
            .bearer_auth(key)
            .json(&json!({"model": OPENAI_MODEL, "input": text, "voice": resolve_openai_voice(voice), "response_format": "mp3"}))
            .send()
            .await
            .map_err(|_| net())?;
        let status = res.status().as_u16();
        match status {
            200..=299 => {}
            401 | 403 => return Err(err(ErrorKind::Auth, "OpenAI key rejected.")),
            429 => return Err(err(ErrorKind::RateLimit, "OpenAI rate limit reached.")),
            s => return Err(err(ErrorKind::Provider, &format!("Voice error ({s})."))),
        }
        let bytes = res
            .bytes()
            .await
            .map_err(|_| err(ErrorKind::Provider, "Empty audio from OpenAI."))?;
        if bytes.is_empty() {
            return Err(err(ErrorKind::Provider, "Empty audio from OpenAI."));
        }
        Ok(bytes.to_vec())
    };
    guarded_bytes(cancel, OPENAI_TIMEOUT, "Voice request timed out.", work).await
}

/// `guarded` for byte results.
async fn guarded_bytes(
    cancel: &CancellationToken,
    limit: Duration,
    msg: &str,
    work: impl std::future::Future<Output = Result<Vec<u8>, ProviderError>>,
) -> Result<Vec<u8>, ProviderError> {
    tokio::select! {
        _ = cancel.cancelled() => Err(err(ErrorKind::Cancelled, "Cancelled.")),
        _ = tokio::time::sleep(limit) => Err(err(ErrorKind::Timeout, msg)),
        r = work => r,
    }
}

/// WAV bytes for one chunk of text.
pub async fn synthesize_gemini(
    client: &reqwest::Client,
    base: &str,
    text: &str,
    api_key: Option<&str>,
    voice: &str,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, ProviderError> {
    let Some(key) = api_key.filter(|k| !k.is_empty()) else {
        return Err(err(ErrorKind::NoKey, "No Gemini key. Add one in Settings."));
    };
    let body = json!({
        "contents": [{ "parts": [{ "text": text }] }],
        "generationConfig": {
            "responseModalities": ["AUDIO"],
            "speechConfig": { "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": resolve_gemini_voice(voice) } } },
        },
    });
    let start = WORKING_MODEL
        .load(Ordering::Relaxed)
        .min(GEMINI_MODELS.len() - 1);
    for (m, model) in GEMINI_MODELS.iter().enumerate().skip(start) {
        let url = format!("{base}/{model}:generateContent");
        let work = async {
            let res = client
                .post(&url)
                .header("x-goog-api-key", key)
                .json(&body)
                .send()
                .await
                .map_err(|_| net())?;
            let status = res.status().as_u16();
            if !(200..300).contains(&status) {
                let msg = res
                    .json::<Value>()
                    .await
                    .ok()
                    .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
                    .unwrap_or_default();
                let tag = match status {
                    401 | 403 => "auth",
                    400 if msg.to_lowercase().contains("api key") => "auth",
                    429 => "rate",
                    404 | 400 if m < GEMINI_MODELS.len() - 1 => "next", // model unavailable for this key
                    _ => "other",
                };
                return Err(match tag {
                    "auth" => err(ErrorKind::Auth, "Gemini key rejected."),
                    "rate" => err(ErrorKind::RateLimit, "Gemini rate limit reached."),
                    "next" => err(ErrorKind::NoKey, "next-model"),
                    _ => err(ErrorKind::Provider, &format!("Voice error ({status}).")),
                });
            }
            let v: Value = res
                .json()
                .await
                .map_err(|_| err(ErrorKind::Provider, "Empty audio from Gemini."))?;
            let part = v["candidates"][0]["content"]["parts"]
                .as_array()
                .and_then(|ps| {
                    ps.iter().find(|p| {
                        p["inlineData"]["data"]
                            .as_str()
                            .is_some_and(|d| !d.is_empty())
                    })
                });
            let Some(part) = part else {
                return Err(err(ErrorKind::Provider, "Empty audio from Gemini."));
            };
            let raw = B64
                .decode(part["inlineData"]["data"].as_str().unwrap_or(""))
                .map_err(|_| err(ErrorKind::Provider, "Empty audio from Gemini."))?;
            if raw.is_empty() {
                return Err(err(ErrorKind::Provider, "Empty audio from Gemini."));
            }
            WORKING_MODEL.store(m, Ordering::Relaxed);
            Ok(if is_wav(&raw) {
                raw
            } else {
                pcm_to_wav(
                    &raw,
                    rate_of(part["inlineData"]["mimeType"].as_str().unwrap_or("")),
                )
            })
        };
        match guarded_bytes(cancel, GEMINI_TIMEOUT, "Voice request timed out.", work).await {
            Err(e) if e.kind == ErrorKind::NoKey && e.message == "next-model" => continue,
            r => return r,
        }
    }
    Err(err(
        ErrorKind::Provider,
        "Voice error (no Gemini speech model available).",
    ))
}

#[cfg(test)]
pub fn reset_working_model() {
    WORKING_MODEL.store(0, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::serve;
    use tokio::sync::Mutex;

    // The model index is process-wide; tests that touch it must not interleave.
    static LOCK: Mutex<()> = Mutex::const_new(());

    #[test]
    fn voices_fall_back_to_defaults() {
        assert_eq!(resolve_openai_voice("nova"), "nova");
        assert_eq!(resolve_openai_voice("Microsoft David"), "marin");
        assert_eq!(resolve_gemini_voice("Puck"), "Puck");
        assert_eq!(resolve_gemini_voice("marin"), "Kore");
    }

    #[test]
    fn pcm_is_wrapped_in_a_valid_header() {
        let w = pcm_to_wav(&[1, 2, 3, 4], 24000);
        assert_eq!(w.len(), 48);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes([w[24], w[25], w[26], w[27]]), 24000);
        assert_eq!(u32::from_le_bytes([w[40], w[41], w[42], w[43]]), 4);
    }

    #[test]
    fn the_sample_rate_comes_from_the_mime_type() {
        assert_eq!(rate_of("audio/L16;codec=pcm;rate=24000"), 24000);
        assert_eq!(rate_of("audio/L16;rate=16000"), 16000);
        assert_eq!(rate_of("audio/L16"), 24000);
    }

    #[tokio::test]
    async fn openai_returns_audio_bytes_and_maps_errors() {
        let c = reqwest::Client::new();
        let base = serve("200 OK", b"MP3DATA".to_vec(), 3).await;
        assert_eq!(
            synthesize_openai(
                &c,
                &base,
                "hi",
                Some("k"),
                "nova",
                &CancellationToken::new()
            )
            .await
            .unwrap(),
            b"MP3DATA"
        );
        for (status, kind) in [
            ("401 Unauthorized", ErrorKind::Auth),
            ("429 Too Many Requests", ErrorKind::RateLimit),
            ("500 Internal Server Error", ErrorKind::Provider),
        ] {
            let base = serve(status, vec![], 0).await;
            assert_eq!(
                synthesize_openai(
                    &c,
                    &base,
                    "hi",
                    Some("k"),
                    "nova",
                    &CancellationToken::new()
                )
                .await
                .unwrap_err()
                .kind,
                kind,
                "{status}"
            );
        }
        assert_eq!(
            synthesize_openai(
                &c,
                "http://127.0.0.1:1",
                "hi",
                None,
                "nova",
                &CancellationToken::new()
            )
            .await
            .unwrap_err()
            .kind,
            ErrorKind::NoKey
        );
    }

    #[tokio::test]
    async fn gemini_wraps_pcm_and_reads_the_rate() {
        let _g = LOCK.lock().await;
        reset_working_model();
        let pcm = vec![0u8; 100];
        let body = json!({"candidates":[{"content":{"parts":[{"inlineData":{"mimeType":"audio/L16;codec=pcm;rate=16000","data":B64.encode(&pcm)}}]}}]}).to_string();
        let base = serve("200 OK", body.into_bytes(), 0).await;
        let w = synthesize_gemini(
            &reqwest::Client::new(),
            &base,
            "hi",
            Some("k"),
            "Puck",
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(w.len(), 144);
        assert_eq!(u32::from_le_bytes([w[24], w[25], w[26], w[27]]), 16000);
    }

    #[tokio::test]
    async fn gemini_errors_map_like_orbit() {
        let _g = LOCK.lock().await;
        reset_working_model();
        let c = reqwest::Client::new();
        let auth = serve("403 Forbidden", vec![], 0).await;
        assert_eq!(
            synthesize_gemini(
                &c,
                &auth,
                "hi",
                Some("k"),
                "Kore",
                &CancellationToken::new()
            )
            .await
            .unwrap_err()
            .kind,
            ErrorKind::Auth
        );
        let rate = serve("429 Too Many Requests", vec![], 0).await;
        assert_eq!(
            synthesize_gemini(
                &c,
                &rate,
                "hi",
                Some("k"),
                "Kore",
                &CancellationToken::new()
            )
            .await
            .unwrap_err()
            .kind,
            ErrorKind::RateLimit
        );
        let empty = serve(
            "200 OK",
            br#"{"candidates":[{"content":{"parts":[{"text":"x"}]}}]}"#.to_vec(),
            0,
        )
        .await;
        assert_eq!(
            synthesize_gemini(
                &c,
                &empty,
                "hi",
                Some("k"),
                "Kore",
                &CancellationToken::new()
            )
            .await
            .unwrap_err()
            .message,
            "Empty audio from Gemini."
        );
        // Every model missing: falls through all three and says so.
        let missing = serve("404 Not Found", vec![], 0).await;
        reset_working_model();
        assert_eq!(
            synthesize_gemini(
                &c,
                &missing,
                "hi",
                Some("k"),
                "Kore",
                &CancellationToken::new()
            )
            .await
            .unwrap_err()
            .message,
            "Voice error (404)."
        );
    }

    #[tokio::test]
    async fn cancel_wins() {
        let c = CancellationToken::new();
        c.cancel();
        let base = serve("200 OK", vec![1], 0).await;
        assert_eq!(
            synthesize_openai(&reqwest::Client::new(), &base, "hi", Some("k"), "nova", &c)
                .await
                .unwrap_err()
                .kind,
            ErrorKind::Cancelled
        );
    }
}
