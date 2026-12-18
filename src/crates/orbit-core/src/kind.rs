//! Classify a captured selection and order ring actions by relevance. Never logs text.
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionKind {
    Word,
    Sentence,
    Paragraph,
    Code,
    Url,
    Other,
}

/// Relevant actions first, per kind. Anything not listed keeps its default position after these.
pub fn priority(kind: SelectionKind) -> &'static [&'static str] {
    match kind {
        SelectionKind::Word => &["explain", "synonyms", "examples", "translate"],
        SelectionKind::Sentence => &["translate", "rewrite", "simplify", "explain", "fix"],
        SelectionKind::Paragraph => &["summarize", "simplify", "translate", "rewrite"],
        SelectionKind::Code => &["explain", "fix"],
        SelectionKind::Url => &["summarize", "explain"],
        SelectionKind::Other => &[],
    }
}

const MAX_WORD_TOKENS: usize = 2;
const MAX_WORD_CHARS: usize = 40;
const MAX_SENTENCE_WORDS: usize = 35;
const MAX_SENTENCES: usize = 2;

struct Res {
    url: Regex,
    code: Vec<Regex>,
    sentence_end: Regex,
    blank_line: Regex,
}

fn res() -> &'static Res {
    static R: OnceLock<Res> = OnceLock::new();
    R.get_or_init(|| Res {
        url: Regex::new(r"(?i)^(?:(?:https?|ftp)://|www\.)\S+$").unwrap(),
        // Each regex is one "code signal"; two distinct signals mark the text as code.
        code: [
            r"(?m)[;{}]\s*$",
            r"=>|===|!==|&&|\|\||::|->|\+\+|<=|>=",
            r"(?m)^\s*(?:function|const|let|var|def|class|import|export|return|if|else|for|while|public|private|package|using|SELECT|#include)\b.*[({=:;]",
            r"\b[A-Za-z_$][\w$]+\([^()\n]*\)",
            r"(?m)^\s*[A-Za-z_$][\w$.]*\s*=\s*[^=\s]",
            r"(?i)</?[a-z][a-z0-9-]*(?:\s[^<>]*)?/?>",
            r"(?m)^\s*(?://|/\*|\*\s|#!)",
            r"(?m)^(?: {2,}|\t)\S",
        ]
        .iter()
        .map(|p| Regex::new(p).unwrap())
        .collect(),
        sentence_end: Regex::new(r"[.!?\u{2026}]+(?:\s+|$)").unwrap(),
        blank_line: Regex::new(r"\n\s*\n").unwrap(),
    })
}

fn count_sentences(text: &str) -> usize {
    res()
        .sentence_end
        .split(text)
        .filter(|p| !p.trim().is_empty())
        .count()
}

pub fn classify_selection(raw: Option<&str>) -> SelectionKind {
    let text = raw.unwrap_or("").trim();
    if text.is_empty() {
        return SelectionKind::Other;
    }
    let r = res();
    if r.url.is_match(text) {
        return SelectionKind::Url;
    }
    if r.code.iter().filter(|re| re.is_match(text)).count() >= 2 {
        return SelectionKind::Code;
    }
    let words = text.split_whitespace().count();
    if words <= MAX_WORD_TOKENS && text.encode_utf16().count() <= MAX_WORD_CHARS {
        return SelectionKind::Word;
    }
    if words > MAX_SENTENCE_WORDS
        || r.blank_line.is_match(text)
        || count_sentences(text) > MAX_SENTENCES
    {
        return SelectionKind::Paragraph;
    }
    SelectionKind::Sentence
}

/// The one action the selection badge offers beside the Orbit mark: a word is translated, a sentence or code explained,
/// a paragraph or link summarized. Unknown text (apps that hide the selection from UI Automation) gets Translate.
pub fn badge_action(kind: SelectionKind) -> &'static str {
    match kind {
        SelectionKind::Word | SelectionKind::Other => "translate",
        SelectionKind::Sentence | SelectionKind::Code => "explain",
        SelectionKind::Paragraph | SelectionKind::Url => "summarize",
    }
}

/// Returns ids reordered for the kind. Stable; every input id appears exactly once.
pub fn order_action_ids(ids: &[String], kind: SelectionKind) -> Vec<String> {
    let mut first: Vec<String> = Vec::new();
    for p in priority(kind) {
        if ids.iter().any(|i| i == p) && !first.iter().any(|f| f == p) {
            first.push((*p).to_string());
        }
    }
    let rest = ids.iter().filter(|i| !first.contains(i)).cloned();
    first.iter().cloned().chain(rest).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use SelectionKind::*;

    fn k(s: &str) -> SelectionKind {
        classify_selection(Some(s))
    }

    #[test]
    fn badge_offers_one_action_per_kind() {
        let b = |s: Option<&str>| badge_action(classify_selection(s));
        assert_eq!(b(Some("ephemeral")), "translate");
        assert_eq!(b(None), "translate");
        assert_eq!(
            b(Some(
                "The committee decided to postpone the vote until the spring session."
            )),
            "explain"
        );
        let para = "One sentence here. ".repeat(12);
        assert_eq!(b(Some(&para)), "summarize");
        assert_eq!(b(Some("https://example.com/a")), "summarize");
    }

    #[test]
    fn empty_and_missing_are_other() {
        assert_eq!(classify_selection(None), Other);
        assert_eq!(k("   "), Other);
    }

    #[test]
    fn urls() {
        assert_eq!(k("https://example.com/a?b=1"), Url);
        assert_eq!(k("www.example.com"), Url);
    }

    #[test]
    fn words_and_sentences_and_paragraphs() {
        assert_eq!(k("ephemeral"), Word);
        assert_eq!(k("kick off"), Word);
        assert_eq!(k("The quick brown fox jumps over the lazy dog."), Sentence);
        assert_eq!(k("One. Two. Three sentences here."), Paragraph);
        assert_eq!(k("First paragraph.\n\nSecond paragraph."), Paragraph);
    }

    #[test]
    fn code_needs_two_signals() {
        assert_eq!(k("const x = foo(1);\nreturn x;"), Code);
        assert_ne!(k("hello (world)"), Code);
    }

    #[test]
    fn ordering_is_stable_and_complete() {
        let ids: Vec<String> = ["translate", "explain", "examples", "synonyms", "rewrite"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let o = order_action_ids(&ids, Word);
        assert_eq!(
            o,
            ["explain", "synonyms", "examples", "translate", "rewrite"]
        );
        assert_eq!(order_action_ids(&ids, Other), ids);
    }
}
