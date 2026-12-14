//! Pure parts of push-to-talk voice commands. Ported from `voice-core.ts`.
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

/// A shorter press is a slip: ignored without a word.
pub const MIN_PRESS_MS: u64 = 400;
/// Hard cap on one recording.
pub const MAX_RECORD_MS: u64 = 30_000;
/// Less recorded sound than this is not worth sending.
pub const MIN_AUDIO_MS: f64 = 250.0;
/// How often the app asks whether the keys are still down.
pub const POLL_MS: u64 = 30;
/// 30 s of 16 kHz mono 16-bit is 960 KB.
const MAX_WAV_BYTES: usize = 1_200_000;
/// The longest selection a spoken request will carry; the provider's own cap still applies on top.
pub const MAX_SELECTION_CHARS: usize = 20_000;

fn key_code(key: &str) -> Option<u16> {
    let b = key.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_uppercase() || b[0].is_ascii_digit()) {
        return Some(b[0] as u16); // VK_A..VK_Z and VK_0..VK_9 equal their ASCII codes
    }
    if let Some(n) = key.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=24).contains(&n) && n < 100 {
            return Some(0x6f + n);
        }
    }
    Some(match key {
        "Space" => 0x20,
        "Tab" => 0x09,
        "Backspace" => 0x08,
        "Delete" => 0x2e,
        "Insert" => 0x2d,
        "Home" => 0x24,
        "End" => 0x23,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "Up" => 0x26,
        "Down" => 0x28,
        "Left" => 0x25,
        "Right" => 0x27,
        "`" => 0xc0,
        "-" => 0xbd,
        "=" => 0xbb,
        "[" => 0xdb,
        "]" => 0xdd,
        "\\" => 0xdc,
        ";" => 0xba,
        "'" => 0xde,
        "," => 0xbc,
        "." => 0xbe,
        "/" => 0xbf,
        _ => return None,
    })
}

/// What `keys::held` needs to tell whether an accelerator is still held: one group of virtual-key codes per key
/// (alternatives within a group: Win is either Windows key). None for an unknown key.
pub fn held_spec(accelerator: &str) -> Option<Vec<Vec<u16>>> {
    let parts: Vec<&str> = accelerator.split('+').collect();
    let mut groups: Vec<Vec<u16>> = vec![];
    for (i, p) in parts.iter().enumerate() {
        if i == parts.len() - 1 {
            let key = if p.chars().count() == 1 {
                p.to_uppercase()
            } else {
                (*p).to_string()
            };
            groups.push(vec![key_code(&key)?]);
        } else {
            groups.push(match *p {
                "Control" | "Ctrl" => vec![0x11],
                "Alt" => vec![0x12],
                "Shift" => vec![0x10],
                "Super" | "Meta" => vec![0x5b, 0x5c],
                _ => return None,
            });
        }
    }
    (groups.len() >= 2).then_some(groups)
}

/// A press shorter than MIN_PRESS_MS is dropped.
pub fn long_enough(press_ms: u64) -> bool {
    press_ms >= MIN_PRESS_MS
}

/// The recorder's reply is untrusted input: true if the bytes are a plausible mono 16-bit PCM file within the size cap.
pub fn check_wav(data: &[u8]) -> bool {
    if data.len() < 44 || data.len() > MAX_WAV_BYTES {
        return false;
    }
    let u16_at = |o: usize| u16::from_le_bytes([data[o], data[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
    if &data[0..4] != b"RIFF"
        || &data[8..12] != b"WAVE"
        || &data[12..16] != b"fmt "
        || &data[36..40] != b"data"
    {
        return false;
    }
    if u16_at(20) != 1 || u16_at(22) != 1 || u16_at(34) != 16 {
        return false;
    }
    let rate = u32_at(24);
    (8000..=48000).contains(&rate) && u32_at(40) as usize == data.len() - 44
}

/// Length of sound in a WAV that passed `check_wav`, in ms.
pub fn wav_ms(wav: &[u8]) -> f64 {
    let rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]) as f64;
    ((wav.len() - 44) as f64 / 2.0 / rate) * 1000.0
}

fn words(list: &str) -> HashSet<&str> {
    list.split(' ').collect()
}

type WordSets = (
    HashSet<&'static str>,
    HashSet<&'static str>,
    HashSet<&'static str>,
    Regex,
);

/// Does a spoken request talk about the text the user has selected? A local word rule, so the selection is read and sent
/// only when it is meant: the words are matched without accents, in English, French, Spanish, German and Arabic.
pub fn refers_to_selection(transcript: &str) -> bool {
    static SETS: OnceLock<WordSets> = OnceLock::new();
    let (selection, edit, pronouns, word) = SETS.get_or_init(|| {
        (
            words("this these selection selected highlighted ce cet cette ces ceci cela selection selectionne selectionnee esto este esta estos estas seleccion seleccionado seleccionada dies diese dieses diesen dieser auswahl ausgewahlt markiert markierte هذا هذه هذي هؤلاء المحدد المحددة تحديد"),
            words("rewrite reword rephrase shorten shorter fix correct translate summarize summarise simplify improve proofread expand polish formal reecris reecrire reformule reformuler raccourcis raccourcir corrige corriger traduis traduire resume resumer simplifie ameliore ameliorer reescribe reformula acorta traduce simplifica mejora corrigelo uberarbeite formuliere kurze ubersetze fasse korrigiere verbessere vereinfache ترجم لخص صحح اختصر حسن"),
            words("it le la lo les los las es ihn sie ها ه"),
            Regex::new(r"\p{L}+").unwrap(),
        )
    });
    let folded: String = transcript
        .to_lowercase()
        .nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect();
    let ws: Vec<&str> = word.find_iter(&folded).map(|m| m.as_str()).collect();
    if ws.iter().any(|w| selection.contains(w)) {
        return true;
    }
    ws.iter().any(|w| edit.contains(w)) && ws.iter().any(|w| pronouns.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_spec_maps_keys() {
        assert_eq!(
            held_spec("Control+Alt+M"),
            Some(vec![vec![0x11], vec![0x12], vec![0x4d]])
        );
        assert_eq!(
            held_spec("Control+Alt+Space"),
            Some(vec![vec![0x11], vec![0x12], vec![0x20]])
        );
        assert_eq!(
            held_spec("Super+F9"),
            Some(vec![vec![0x5b, 0x5c], vec![0x6f + 9]])
        );
        assert_eq!(
            held_spec("Control+Alt+m"),
            Some(vec![vec![0x11], vec![0x12], vec![0x4d]])
        );
    }

    #[test]
    fn hold_spec_rejects_bad_input() {
        assert!(held_spec("M").is_none());
        assert!(held_spec("Control+Foo").is_none());
        assert!(held_spec("Hyper+M").is_none());
        assert!(held_spec("Control+F25").is_none());
    }

    #[test]
    fn short_presses_are_slips() {
        assert!(!long_enough(399));
        assert!(long_enough(400));
    }

    fn wav(rate: u32, samples: usize) -> Vec<u8> {
        let bytes = samples * 2;
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&((36 + bytes) as u32).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&(rate * 2).to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&(bytes as u32).to_le_bytes());
        v.extend(std::iter::repeat_n(0u8, bytes));
        v
    }

    #[test]
    fn wav_checks_header_and_size() {
        let ok = wav(16000, 8000);
        assert!(check_wav(&ok));
        assert!((wav_ms(&ok) - 500.0).abs() < 0.01);
        assert!(!check_wav(&ok[..40]));
        assert!(!check_wav(&wav(4000, 100)));
        assert!(!check_wav(&wav(16000, 700_000)));
        let mut bad = ok.clone();
        bad[0] = b'X';
        assert!(!check_wav(&bad));
        let mut stereo = ok.clone();
        stereo[22] = 2;
        assert!(!check_wav(&stereo));
        let mut wrong_len = ok;
        wrong_len.push(0);
        assert!(!check_wav(&wrong_len));
    }

    #[test]
    fn selection_words_in_five_languages() {
        for t in [
            "make this shorter",
            "Réécris cette phrase",
            "traduce esto",
            "fasse diese Auswahl zusammen",
            "ترجم هذا",
            "summarize the selection",
        ] {
            assert!(refers_to_selection(t), "{t}");
        }
    }

    #[test]
    fn an_edit_verb_with_a_pronoun_refers_too() {
        assert!(refers_to_selection("translate it"));
        assert!(refers_to_selection("raccourcis le"));
        assert!(!refers_to_selection("translate"));
    }

    #[test]
    fn other_requests_do_not_touch_the_selection() {
        assert!(!refers_to_selection("what is the capital of France"));
        assert!(!refers_to_selection("tell me a joke"));
        assert!(!refers_to_selection(""));
    }
}
