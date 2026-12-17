//! Text preparation for reading aloud. Ported from `speech-text.ts`.
//! Lengths and cut points count characters, not UTF-16 units (they differ only for text outside the basic plane).
use regex::Regex;
use std::sync::OnceLock;

const MAX_CHARS: usize = 20_000;
/// How much of a voice command's answer is read aloud.
pub const VOICE_ANSWER_MAX: usize = 800;
/// Short utterances: some voices stall on very long ones.
pub const CHUNK_MAX: usize = 220;

struct Res {
    scripts: Vec<(&'static str, Regex)>,
    han: Regex,
    kana: Regex,
    latin: Regex,
    line_break: Regex,
    spaces: Regex,
    sentence: Regex,
    letter_or_digit: Regex,
    para_split: Regex,
    sentence_end: Regex,
}

fn res() -> &'static Res {
    static R: OnceLock<Res> = OnceLock::new();
    R.get_or_init(|| {
        let s = |n: &'static str, p: &str| (n, Regex::new(p).unwrap());
        Res {
            scripts: vec![
                s("ru", r"\p{Cyrillic}"),
                s("ar", r"\p{Arabic}"),
                s("he", r"\p{Hebrew}"),
                s("el", r"\p{Greek}"),
                s("ko", r"\p{Hangul}"),
                s("th", r"\p{Thai}"),
                s("hi", r"\p{Devanagari}"),
            ],
            han: Regex::new(r"\p{Han}").unwrap(),
            kana: Regex::new(r"[\p{Hiragana}\p{Katakana}]").unwrap(),
            latin: Regex::new(r"\p{Latin}").unwrap(),
            line_break: Regex::new(r"([^.!?\u{2026}\u{3002}\u{ff01}\u{ff1f}\s])[ \t]*\n+\s*")
                .unwrap(),
            spaces: Regex::new(r"\s+").unwrap(),
            sentence: Regex::new(
                r"[^.!?\u{2026}\u{3002}\u{ff01}\u{ff1f}]+[.!?\u{2026}\u{3002}\u{ff01}\u{ff1f}]*",
            )
            .unwrap(),
            letter_or_digit: Regex::new(r"[\p{L}\p{N}]").unwrap(),
            para_split: Regex::new(r"\n\s*\n").unwrap(),
            sentence_end: Regex::new(r"^[\s\S]*[.!?\u{2026}\u{3002}\u{ff01}\u{ff1f}](?:\s|$)")
                .unwrap(),
        }
    })
}

fn count(text: &str, re: &Regex) -> usize {
    re.find_iter(text).count()
}

/// Language prefix for the dominant non-Latin script ("ru", "ja", ...), or "" for Latin or unknown text.
/// Latin script covers many languages, so the caller keeps the user's own voice choice for it.
pub fn detect_lang(text: &str) -> String {
    let r = res();
    let mut tally: Vec<(&str, usize)> = r
        .scripts
        .iter()
        .map(|(l, re)| (*l, count(text, re)))
        .collect();
    let han = count(text, &r.han);
    let kana = count(text, &r.kana);
    tally.push((if kana > 0 { "ja" } else { "zh" }, han + kana));
    let latin = count(text, &r.latin);
    let mut best = ("", 0usize);
    for t in tally {
        if t.1 > best.1 {
            best = t;
        }
    }
    if best.1 > latin {
        best.0.to_string()
    } else {
        String::new()
    }
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

fn take_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Index (in chars) of the last occurrence of `pat` that starts at or before `max`, or -1.
fn last_index_of(rest: &[char], pat: &[char], max: usize) -> isize {
    let mut best = -1isize;
    let upto = max.min(rest.len().saturating_sub(pat.len()));
    for i in 0..=upto {
        if rest.len() >= i + pat.len() && rest[i..i + pat.len()] == *pat {
            best = i as isize;
        }
    }
    best
}

/// `hardSplit` where each piece may have its own limit, starting from piece number `from`.
fn hard_split_sized(s: &str, limit_for: &dyn Fn(usize) -> usize, from: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut rest: Vec<char> = s.trim().chars().collect();
    while rest.len() > limit_for(from + out.len()) {
        let max = limit_for(from + out.len());
        let a = last_index_of(&rest, &[',', ' '], max);
        let b = last_index_of(&rest, &[' '], max);
        let mut cut = a.max(b);
        if cut < (max / 2) as isize {
            cut = max as isize;
        }
        let cut = cut as usize;
        out.push(rest[..cut].iter().collect::<String>().trim().to_string());
        rest = rest[cut..]
            .iter()
            .collect::<String>()
            .trim()
            .chars()
            .collect();
    }
    if !rest.is_empty() {
        out.push(rest.iter().collect::<String>());
    }
    out
}

/// Splits text into short sentence-aligned pieces for the speech queue. Caps total length.
/// `limits` is a list: piece k is limited to `limits[k]` (the last value repeats), so a cloud voice can start on a short
/// first piece and only then work on longer ones.
pub fn chunk_text(text: &str, limits: &[usize]) -> Vec<String> {
    let limits: &[usize] = if limits.is_empty() {
        &[CHUNK_MAX]
    } else {
        limits
    };
    let limit_for = |k: usize| limits[k.min(limits.len() - 1)];
    let r = res();
    let cut = take_chars(text, MAX_CHARS).replace('\r', "");
    let clean = r.line_break.replace_all(&cut, "$1. ");
    let clean = r.spaces.replace_all(&clean, " ");
    let clean = clean.trim();
    let mut chunks: Vec<String> = vec![];
    let mut cur = String::new();
    let flush = |cur: &mut String, chunks: &mut Vec<String>| {
        if !cur.trim().is_empty() {
            chunks.push(cur.trim().to_string());
        }
        cur.clear();
    };
    for m in r.sentence.find_iter(clean) {
        let s = m.as_str();
        let room = limit_for(chunks.len());
        if char_len(s) > room {
            flush(&mut cur, &mut chunks);
            let base = chunks.len();
            for piece in hard_split_sized(s, &limit_for, base) {
                chunks.push(piece);
            }
        } else if char_len(&cur) + char_len(s) > room {
            flush(&mut cur, &mut chunks);
            cur = s.to_string();
        } else {
            cur.push_str(s);
        }
    }
    flush(&mut cur, &mut chunks);
    chunks
        .into_iter()
        .filter(|c| r.letter_or_digit.is_match(c))
        .collect()
}

/// Longest piece sent to a streaming voice in one request, in characters.
pub const PIECE_MAX: usize = 1500;
/// A first sentence shorter than this ("Yes.") waits for the next one.
const PIECE_MIN: usize = 20;

/// How many bytes of `rest` to read aloud next. `done` is false while more text is still being written: then only whole
/// sentences count, and `None` means wait.
pub fn next_piece(rest: &str, done: bool) -> Option<usize> {
    let limit = rest
        .char_indices()
        .nth(PIECE_MAX)
        .map_or(rest.len(), |(i, _)| i);
    if done && limit == rest.len() {
        return (!rest.trim().is_empty()).then_some(limit);
    }
    let (mut sentence, mut space) = (None, None);
    for (n, (i, c)) in rest[..limit].char_indices().enumerate() {
        let end = i + c.len_utf8();
        let before_space = rest[end..].starts_with(char::is_whitespace);
        let wide = matches!(c, '\u{3002}' | '\u{ff01}' | '\u{ff1f}'); // no space follows these
        let mark = matches!(c, '.' | '!' | '?' | '\u{2026}' | '\u{61f}' | '\n');
        if n + 1 >= PIECE_MIN && (wide || c == '\n' || (mark && before_space)) {
            sentence = Some(end);
        }
        if c.is_whitespace() {
            space = Some(end);
        }
    }
    let full = limit < rest.len();
    sentence.or(if full { space.or(Some(limit)) } else { None })
}

/// The part of an answer worth reading out: all of it when short, otherwise whole paragraphs up to `max` characters,
/// or when the first paragraph alone is longer, its sentences up to `max`. The result card still shows everything.
pub fn first_speakable(text: &str, max: usize) -> String {
    let r = res();
    let t = text.replace('\r', "");
    let t = t.trim();
    if char_len(t) <= max {
        return t.to_string();
    }
    let mut out = String::new();
    for para in r.para_split.split(t) {
        let next = if out.is_empty() {
            para.to_string()
        } else {
            format!("{out}\n\n{para}")
        };
        if char_len(&next) > max {
            break;
        }
        out = next;
    }
    if !out.is_empty() {
        return out;
    }
    let head = take_chars(t, max);
    match r.sentence_end.find(&head) {
        // The match ends after the whitespace that followed the mark; the mark is what counts.
        Some(m) => m.as_str().trim_end().to_string(),
        None => head.trim().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_non_latin_scripts_only() {
        assert_eq!(detect_lang("Привет, как дела?"), "ru");
        assert_eq!(detect_lang("مرحبا بالعالم"), "ar");
        assert_eq!(detect_lang("こんにちは世界"), "ja");
        assert_eq!(detect_lang("你好世界"), "zh");
        assert_eq!(detect_lang("안녕하세요"), "ko");
        assert_eq!(detect_lang("Hello world"), "");
        assert_eq!(detect_lang("Hello мир and more latin text here"), "");
        assert_eq!(detect_lang(""), "");
    }

    #[test]
    fn a_piece_waits_for_a_whole_sentence_while_text_is_still_coming() {
        assert_eq!(next_piece("The fox jumps over", false), None);
        assert_eq!(next_piece("The fox jumps over the dog.", false), None); // 3.14 could still follow
        let s = "The fox jumps over the dog. And th";
        assert_eq!(next_piece(s, false), Some(27));
        assert_eq!(next_piece(" And then", true), Some(9));
        assert_eq!(next_piece("Yes. Then it", false), None);
        assert_eq!(next_piece("  \n", true), None);
        let zh = "\u{4f60}".repeat(25) + "\u{3002}\u{4f60}";
        assert_eq!(next_piece(&zh, false), Some(26 * 3));
    }

    #[test]
    fn long_text_is_cut_at_a_sentence_then_a_space_and_nothing_is_lost() {
        for unit in ["A sentence of words. ", "words without any end ", "x"] {
            let text = unit.repeat(4000 / unit.len());
            let (mut pos, mut joined) = (0, String::new());
            while let Some(n) = next_piece(&text[pos..], true) {
                let piece = &text[pos..pos + n];
                assert!(piece.chars().count() <= PIECE_MAX);
                if unit.starts_with('A') && pos + n < text.len() {
                    assert!(piece.ends_with('.'), "{piece:?}");
                }
                joined.push_str(piece);
                pos += n;
            }
            assert_eq!(joined.trim_end(), text.trim_end());
        }
    }

    #[test]
    fn short_text_is_one_chunk() {
        assert_eq!(
            chunk_text("Hello there. How are you?", &[]),
            vec!["Hello there. How are you?"]
        );
    }

    #[test]
    fn long_text_splits_at_sentences() {
        let s = "First sentence here. Second sentence here. Third sentence here.";
        assert_eq!(
            chunk_text(s, &[25]),
            vec![
                "First sentence here.",
                "Second sentence here.",
                "Third sentence here."
            ]
        );
    }

    #[test]
    fn a_line_break_without_punctuation_becomes_a_pause() {
        assert_eq!(
            chunk_text("Title\nBody text", &[]),
            vec!["Title. Body text"]
        );
    }

    #[test]
    fn a_huge_sentence_is_hard_split_on_spaces() {
        let s = "word ".repeat(100);
        let v = chunk_text(&s, &[50]);
        assert!(v.len() > 5);
        assert!(v.iter().all(|c| c.chars().count() <= 50), "{v:?}");
        assert_eq!(v.join(" ").split(' ').count(), 100);
    }

    #[test]
    fn per_piece_limits_start_small() {
        let s = "Alpha beta gamma delta. Epsilon zeta eta theta iota kappa lambda. Mu nu xi omicron pi rho sigma tau upsilon.";
        let v = chunk_text(s, &[25, 200]);
        assert_eq!(v[0], "Alpha beta gamma delta.");
        assert!(v.len() >= 2);
    }

    #[test]
    fn pieces_without_letters_are_dropped() {
        assert!(chunk_text("... !!! ???", &[]).is_empty());
        // Leading marks are not part of any sentence match, exactly as in Orbit.
        assert_eq!(chunk_text("...Hi!", &[]), vec!["Hi!"]);
    }

    #[test]
    fn arabic_and_cjk_sentence_marks_split() {
        assert_eq!(chunk_text("你好。再见。", &[3]).len(), 2);
    }

    #[test]
    fn first_speakable_keeps_short_text_whole() {
        assert_eq!(first_speakable("  Short answer. ", 800), "Short answer.");
    }

    #[test]
    fn first_speakable_takes_whole_paragraphs() {
        let t = format!(
            "{}\n\n{}\n\n{}",
            "a".repeat(300),
            "b".repeat(300),
            "c".repeat(300)
        );
        let s = first_speakable(&t, 800);
        assert_eq!(s, format!("{}\n\n{}", "a".repeat(300), "b".repeat(300)));
    }

    #[test]
    fn first_speakable_cuts_a_long_paragraph_at_a_sentence() {
        let t = format!("{} {}", "One two three.", "word ".repeat(300));
        assert_eq!(first_speakable(&t, 40), "One two three.");
        let none = "x".repeat(100);
        assert_eq!(first_speakable(&none, 10), "x".repeat(10));
    }
}
