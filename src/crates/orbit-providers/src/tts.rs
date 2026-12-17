//! Text to speech: OpenAI and Gemini voices. Ported from `tts-openai.ts` and `tts-gemini.ts`.
//! The key stays in the main process; the audio goes to the chip page as bytes. Never logs the text or the key.
use crate::stream::LineSplitter;
use crate::{CancellationToken, ErrorKind, ProviderError};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use futures_util::StreamExt;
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
/// Fastest first (first sound measured 2026-12-17: Flash-Lite about 0.5 s, Flash about 2.8 s). A model the key cannot use, or
/// one over its limit (free keys get 3 requests a minute per model), falls through to the next one.
pub const GEMINI_MODELS: [&str; 4] = [
    "gemini-3.8-flash-lite-tts",
    "gemini-3.8-flash-tts",
    "gemini-3.1-flash-tts-preview",
    "gemini-2.5-flash-preview-tts",
];
/// Longest silence accepted from Gemini, before the first sound or between two parts.
const GEMINI_TIMEOUT: Duration = Duration::from_secs(30);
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

/// The first Gemini model this key can use, so later requests skip the ones it cannot.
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

/// Why one model gave no sound.
enum Refused {
    /// This key cannot use the model: skip it from now on.
    Unavailable(ProviderError),
    /// Over its limit, or an empty answer: another model may do it this time.
    Busy(ProviderError),
    Failed(ProviderError),
}

/// Reads `text` aloud with Gemini. `on_pcm` gets the sample rate and 16-bit little-endian mono samples as they arrive.
pub async fn stream_gemini(
    client: &reqwest::Client,
    base: &str,
    text: &str,
    api_key: Option<&str>,
    voice: &str,
    cancel: &CancellationToken,
    mut on_pcm: impl FnMut(u32, &[u8]),
) -> Result<(), ProviderError> {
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
    let mut last = None;
    for (m, model) in GEMINI_MODELS.iter().enumerate().skip(start) {
        let url = format!("{base}/{model}:streamGenerateContent?alt=sse");
        let req = client.post(&url).header("x-goog-api-key", key).json(&body);
        let r = tokio::select! {
            _ = cancel.cancelled() => return Err(err(ErrorKind::Cancelled, "Cancelled.")),
            r = one_model(req, &mut on_pcm) => r,
        };
        match r {
            Ok(()) => return Ok(()),
            Err(Refused::Failed(e)) => return Err(e),
            Err(Refused::Unavailable(e)) => {
                if m < GEMINI_MODELS.len() - 1 && WORKING_MODEL.load(Ordering::Relaxed) == m {
                    WORKING_MODEL.store(m + 1, Ordering::Relaxed);
                }
                last = last.or(Some(e));
            }
            Err(Refused::Busy(e)) => last = Some(e), // says more than a missing model
        }
    }
    Err(last.unwrap_or_else(|| err(ErrorKind::Provider, "Empty audio from Gemini.")))
}

async fn one_model(
    req: reqwest::RequestBuilder,
    on_pcm: &mut impl FnMut(u32, &[u8]),
) -> Result<(), Refused> {
    let late = |_| Refused::Failed(err(ErrorKind::Timeout, "Voice request timed out."));
    let res = tokio::time::timeout(GEMINI_TIMEOUT, req.send())
        .await
        .map_err(late)?
        .map_err(|_| Refused::Failed(net()))?;
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        let msg = res
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v["error"]["message"].as_str().map(str::to_lowercase))
            .unwrap_or_default();
        let other = err(ErrorKind::Provider, &format!("Voice error ({status})."));
        return Err(match status {
            401 | 403 => Refused::Failed(err(ErrorKind::Auth, "Gemini key rejected.")),
            400 if msg.contains("api key") => {
                Refused::Failed(err(ErrorKind::Auth, "Gemini key rejected."))
            }
            429 => Refused::Busy(err(ErrorKind::RateLimit, "Gemini rate limit reached.")),
            404 | 400 => Refused::Unavailable(other),
            _ => Refused::Failed(other),
        });
    }
    let (mut lines, mut body) = (LineSplitter::default(), res.bytes_stream());
    let mut heard = false;
    let mut half: Vec<u8> = vec![]; // a sample split between two parts
    loop {
        let chunk = tokio::time::timeout(GEMINI_TIMEOUT, body.next())
            .await
            .map_err(late)?;
        let ready = match &chunk {
            Some(Ok(c)) => lines.push(c),
            Some(Err(_)) => return Err(Refused::Failed(net())),
            None => lines.finish().into_iter().collect(),
        };
        for line in ready {
            let Some(v) = line
                .strip_prefix("data:")
                .and_then(|d| serde_json::from_str::<Value>(d).ok())
            else {
                continue;
            };
            for part in v["candidates"][0]["content"]["parts"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let data = part["inlineData"]["data"].as_str().unwrap_or("");
                half.extend(B64.decode(data).unwrap_or_default());
                let whole = half.len() & !1;
                if whole > 0 {
                    heard = true;
                    let mime = part["inlineData"]["mimeType"].as_str().unwrap_or("");
                    on_pcm(rate_of(mime), &half[..whole]);
                    half.drain(..whole);
                }
            }
        }
        if chunk.is_none() {
            return if heard {
                Ok(())
            } else {
                Err(Refused::Busy(err(
                    ErrorKind::Provider,
                    "Empty audio from Gemini.",
                )))
            };
        }
    }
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

    async fn read(base: &str) -> (Result<(), ProviderError>, u32, Vec<u8>) {
        let (mut rate, mut pcm) = (0, vec![]);
        let r = stream_gemini(
            &reqwest::Client::new(),
            base,
            "hi",
            Some("k"),
            "Puck",
            &CancellationToken::new(),
            |r, b| {
                assert_eq!(b.len() % 2, 0, "whole samples only");
                rate = r;
                pcm.extend_from_slice(b);
            },
        )
        .await;
        (r, rate, pcm)
    }

    fn sse(parts: &[&[u8]]) -> Vec<u8> {
        let line = |p: &&[u8]| {
            let v = json!({"candidates":[{"content":{"parts":[{"inlineData":{"mimeType":"audio/L16;codec=pcm;rate=16000","data":B64.encode(p)}}]}}]});
            format!("data: {v}\r\n\r\n")
        };
        parts.iter().map(line).collect::<String>().into_bytes()
    }

    #[tokio::test]
    async fn gemini_streams_samples_in_order_and_joins_split_ones() {
        let _g = LOCK.lock().await;
        reset_working_model();
        let base = serve("200 OK", sse(&[&[1, 2, 3], &[4, 5, 6]]), 40).await;
        let (r, rate, pcm) = read(&base).await;
        assert!(r.is_ok());
        assert_eq!((rate, pcm), (16000, vec![1, 2, 3, 4, 5, 6]));
    }

    #[tokio::test]
    async fn gemini_errors_map_like_orbit() {
        let _g = LOCK.lock().await;
        for (status, body, kind, message, next) in [
            (
                "403 Forbidden",
                "",
                ErrorKind::Auth,
                "Gemini key rejected.",
                0,
            ),
            // Busy models are tried again next time, missing ones are not.
            (
                "429 Too Many Requests",
                "",
                ErrorKind::RateLimit,
                "Gemini rate limit reached.",
                0,
            ),
            (
                "404 Not Found",
                "",
                ErrorKind::Provider,
                "Voice error (404).",
                3,
            ),
            (
                "200 OK",
                "data: {}\n\n",
                ErrorKind::Provider,
                "Empty audio from Gemini.",
                0,
            ),
        ] {
            reset_working_model();
            let base = serve(status, body.into(), 0).await;
            let e = read(&base).await.0.unwrap_err();
            assert_eq!((e.kind, e.message.as_str()), (kind, message));
            assert_eq!(WORKING_MODEL.load(Ordering::Relaxed), next, "{status}");
        }
        reset_working_model();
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
