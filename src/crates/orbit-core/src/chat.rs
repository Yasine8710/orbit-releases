//! Chat conversations: validation, trimming and the request that goes to a provider. Ported from `chat-core.ts`.
use crate::prompts::CompletionRequest;
use base64::{
    alphabet, engine::general_purpose::GeneralPurpose, engine::DecodePaddingMode,
    engine::GeneralPurposeConfig, Engine,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::OnceLock;

/// What the chat window sends along as the system prompt. Plain text only: the window shows no Markdown.
pub const CHAT_SYSTEM: &str = "You are Orbit, a helpful assistant in a desktop chat window. Answer clearly and directly, and reply in the language the user writes in. Use plain text without Markdown headings, tables or bold markers; short lists and code are fine.";

pub const CHAT_MAX_MESSAGES: usize = 200;
pub const CHAT_MAX_MESSAGE_CHARS: usize = 20_000;
pub const CHAT_MAX_CHARS: usize = 60_000;
pub const CHAT_MAX_FILES: usize = 5;
pub const CHAT_MAX_IMAGE_BYTES: usize = 5_000_000;
pub const CHAT_MAX_PDF_BYTES: usize = 10_000_000;
pub const CHAT_MAX_TEXT_CHARS: usize = 50_000;
pub const CHAT_MAX_FILE_BYTES: usize = 20_000_000;
/// Chat answers may be longer and slower than a one-shot action.
pub const CHAT_MAX_TOKENS: u32 = 4096;
pub const CHAT_TIMEOUT_SECS: u64 = 120;

const IMAGE_MIME: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttachmentKind {
    Image,
    Pdf,
    Text,
}

/// A file attached to a user message. `data` is base64 for image and pdf, the file's own text for text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub kind: AttachmentKind,
    pub name: String,
    pub mime: String,
    pub data: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

/// One turn of a conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
}

fn base64_ok(s: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9+/]+={0,2}$").unwrap())
        .is_match(s)
}

fn head(data: &str) -> Vec<u8> {
    let engine = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    let cut: String = data.chars().take(24).collect();
    let usable = cut.len() - cut.len() % 4;
    engine
        .decode(cut[..usable].trim_end_matches('='))
        .or_else(|_| engine.decode(&cut))
        .unwrap_or_default()
}

/// Do the first bytes say what the file claims to be? A renamed file must not slip through as an image.
fn magic_ok(a: &Attachment) -> bool {
    let h = head(&a.data);
    let is = |b: &[u8]| h.len() >= b.len() && h[..b.len()] == *b;
    match (a.kind, a.mime.as_str()) {
        (AttachmentKind::Pdf, _) => is(b"%PDF-"),
        (_, "image/png") => is(&[0x89, 0x50, 0x4e, 0x47]),
        (_, "image/jpeg") => is(&[0xff, 0xd8, 0xff]),
        (_, "image/gif") => is(&[0x47, 0x49, 0x46, 0x38]),
        _ => is(b"RIFF") && h.len() >= 12 && &h[8..12] == b"WEBP",
    }
}

fn bytes_of(a: &Attachment) -> usize {
    if a.kind == AttachmentKind::Text {
        0
    } else {
        a.data.len() * 3 / 4
    }
}

fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// One attached file from the window, or None if it is malformed, of a kind we do not take, or over its size cap.
fn parse_attachment(input: &Value) -> Option<Attachment> {
    let o = input.as_object()?;
    let name_raw = o.get("name")?.as_str()?;
    let mime_raw = o.get("mime")?.as_str()?;
    let data = o.get("data")?.as_str().filter(|d| !d.is_empty())?;
    let cleaned: String = name_raw.chars().filter(|c| *c > '\u{1f}').collect();
    let name: String = cleaned.trim().chars().take(120).collect();
    let name = if name.is_empty() {
        "file".to_string()
    } else {
        name
    };
    match o.get("kind")?.as_str()? {
        "text" => (len16(data) <= CHAT_MAX_TEXT_CHARS).then(|| Attachment {
            kind: AttachmentKind::Text,
            name,
            mime: "text/plain".into(),
            data: data.into(),
        }),
        kind @ ("image" | "pdf") => {
            let (kind, mime) = if kind == "pdf" {
                (AttachmentKind::Pdf, "application/pdf".to_string())
            } else {
                (AttachmentKind::Image, mime_raw.to_string())
            };
            if kind == AttachmentKind::Image && !IMAGE_MIME.contains(&mime.as_str()) {
                return None;
            }
            if !base64_ok(data) {
                return None;
            }
            let a = Attachment {
                kind,
                name,
                mime,
                data: data.into(),
            };
            let cap = if kind == AttachmentKind::Pdf {
                CHAT_MAX_PDF_BYTES
            } else {
                CHAT_MAX_IMAGE_BYTES
            };
            (bytes_of(&a) <= cap && magic_ok(&a)).then_some(a)
        }
        _ => None,
    }
}

/// A conversation from the window, checked before it goes anywhere: roles alternate starting with the user and ending
/// with the user, every message has text (or, from the user, a file) and fits the per-message cap. None for anything else.
pub fn parse_chat(input: &Value) -> Option<Vec<ChatMessage>> {
    let arr = input
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= CHAT_MAX_MESSAGES)?;
    let mut out: Vec<ChatMessage> = vec![];
    for (i, m) in arr.iter().enumerate() {
        let want = if i % 2 == 0 {
            Role::User
        } else {
            Role::Assistant
        };
        let role = match m.get("role")?.as_str()? {
            "user" => Role::User,
            "assistant" => Role::Assistant,
            _ => return None,
        };
        if role != want {
            return None;
        }
        let text = m.get("content")?.as_str()?.trim();
        if len16(text) > CHAT_MAX_MESSAGE_CHARS {
            return None;
        }
        let mut attachments = None;
        if let Some(raw) = m.get("attachments") {
            let list = raw
                .as_array()
                .filter(|l| want == Role::User && !l.is_empty() && l.len() <= CHAT_MAX_FILES)?;
            let parsed: Option<Vec<Attachment>> = list.iter().map(parse_attachment).collect();
            let parsed = parsed?;
            if parsed.iter().map(bytes_of).sum::<usize>() > CHAT_MAX_FILE_BYTES {
                return None;
            }
            attachments = Some(parsed);
        }
        if text.is_empty() && attachments.is_none() {
            return None;
        }
        out.push(ChatMessage {
            role: want,
            content: text.to_string(),
            attachments,
        });
    }
    (out.last()?.role == Role::User).then_some(out)
}

/// What a message costs against the history cap: its words plus any text files. Images and PDFs are not text.
fn size(m: &ChatMessage) -> usize {
    len16(&m.content)
        + m.attachments
            .iter()
            .flatten()
            .filter(|a| a.kind == AttachmentKind::Text)
            .map(|a| len16(&a.data))
            .sum::<usize>()
}

/// Drops the oldest question-and-answer pairs until the history fits `max` characters; the newest message always stays.
pub fn trim_chat(messages: &[ChatMessage], max: usize) -> Vec<ChatMessage> {
    let mut from = 0;
    let mut total: usize = messages.iter().map(size).sum();
    while total > max && messages.len() - from > 1 {
        total = total
            .saturating_sub(size(&messages[from]) + messages.get(from + 1).map(size).unwrap_or(0));
        from += 2;
    }
    messages[from.min(messages.len() - 1)..].to_vec()
}

/// Images and PDFs of earlier questions are not sent again: they stay as a note, so the history stays small. Text files stay.
fn drop_old_files(messages: &[ChatMessage]) -> Vec<ChatMessage> {
    let last = messages.len().saturating_sub(1);
    messages
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let Some(files) = m.attachments.as_ref().filter(|_| i != last) else {
                return m.clone();
            };
            let kept: Vec<Attachment> = files
                .iter()
                .filter(|a| a.kind == AttachmentKind::Text)
                .cloned()
                .collect();
            let gone: Vec<&str> = files
                .iter()
                .filter(|a| a.kind != AttachmentKind::Text)
                .map(|a| a.name.as_str())
                .collect();
            let content = if gone.is_empty() {
                m.content.clone()
            } else {
                [
                    m.content.clone(),
                    format!("[Earlier files not shown again: {}]", gone.join(", ")),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
            };
            ChatMessage {
                role: m.role,
                content,
                attachments: (!kept.is_empty()).then_some(kept),
            }
        })
        .collect()
}

pub fn build_chat_request(messages: &[ChatMessage]) -> CompletionRequest {
    let sent = trim_chat(&drop_old_files(messages), CHAT_MAX_CHARS);
    let last = sent.last().map(|m| m.content.clone()).unwrap_or_default();
    CompletionRequest {
        action_id: "chat".into(),
        text: last.clone(),
        target_language: String::new(),
        system: CHAT_SYSTEM.into(),
        prompt: last,
        messages: Some(sent),
    }
}

/// A user message split the way every provider wants it: one text (typed words plus any text files), then the images and PDFs.
pub struct Parts<'a> {
    pub text: String,
    pub images: Vec<&'a Attachment>,
    pub pdfs: Vec<&'a Attachment>,
}

/// Text files go in front of the question as labelled blocks, so the model knows which file it is reading.
pub fn message_parts(m: &ChatMessage) -> Parts<'_> {
    let files = m.attachments.as_deref().unwrap_or(&[]);
    let mut pieces: Vec<String> = files
        .iter()
        .filter(|a| a.kind == AttachmentKind::Text)
        .map(|a| format!("[File: {}]\n{}\n[End of file]", a.name, a.data))
        .collect();
    pieces.push(m.content.clone());
    Parts {
        text: pieces
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        images: files
            .iter()
            .filter(|a| a.kind == AttachmentKind::Image)
            .collect(),
        pdfs: files
            .iter()
            .filter(|a| a.kind == AttachmentKind::Pdf)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // 1x1 PNG
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

    #[test]
    fn roles_must_alternate_and_end_with_the_user() {
        assert!(parse_chat(&json!([{"role":"user","content":"hi"}])).is_some());
        assert!(parse_chat(&json!([{"role":"assistant","content":"hi"}])).is_none());
        assert!(parse_chat(
            &json!([{"role":"user","content":"a"},{"role":"assistant","content":"b"}])
        )
        .is_none());
        assert!(parse_chat(&json!([{"role":"user","content":"a"},{"role":"assistant","content":"b"},{"role":"user","content":"c"}])).is_some());
        assert!(parse_chat(&json!([])).is_none());
        assert!(parse_chat(&json!("x")).is_none());
    }

    #[test]
    fn empty_and_oversized_messages_are_refused() {
        assert!(parse_chat(&json!([{"role":"user","content":"   "}])).is_none());
        assert!(parse_chat(&json!([{"role":"user","content":"a".repeat(20_001)}])).is_none());
        assert!(parse_chat(&json!([{"role":"user","content":"a".repeat(20_000)}])).is_some());
    }

    #[test]
    fn a_file_alone_is_a_message() {
        let m = json!([{"role":"user","content":"","attachments":[{"kind":"text","name":"a.txt","mime":"x","data":"hello"}]}]);
        let p = parse_chat(&m).unwrap();
        assert_eq!(p[0].attachments.as_ref().unwrap()[0].mime, "text/plain");
    }

    #[test]
    fn images_need_matching_magic_bytes() {
        let ok = json!([{"role":"user","content":"look","attachments":[{"kind":"image","name":"p.png","mime":"image/png","data":PNG}]}]);
        assert!(parse_chat(&ok).is_some());
        let renamed = json!([{"role":"user","content":"look","attachments":[{"kind":"image","name":"p.jpg","mime":"image/jpeg","data":PNG}]}]);
        assert!(parse_chat(&renamed).is_none());
        let bad_mime = json!([{"role":"user","content":"x","attachments":[{"kind":"image","name":"p","mime":"image/bmp","data":PNG}]}]);
        assert!(parse_chat(&bad_mime).is_none());
        let not_b64 = json!([{"role":"user","content":"x","attachments":[{"kind":"image","name":"p","mime":"image/png","data":"not base64!"}]}]);
        assert!(parse_chat(&not_b64).is_none());
    }

    #[test]
    fn pdfs_are_checked_by_their_header() {
        let pdf = base64_of(b"%PDF-1.4 hello");
        let ok = json!([{"role":"user","content":"read","attachments":[{"kind":"pdf","name":"a.pdf","mime":"whatever","data":pdf}]}]);
        let p = parse_chat(&ok).unwrap();
        assert_eq!(
            p[0].attachments.as_ref().unwrap()[0].mime,
            "application/pdf"
        );
        let fake = base64_of(b"not a pdf at all.....");
        let bad = json!([{"role":"user","content":"read","attachments":[{"kind":"pdf","name":"a.pdf","mime":"x","data":fake}]}]);
        assert!(parse_chat(&bad).is_none());
    }

    fn base64_of(b: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(b)
    }

    #[test]
    fn attachments_only_on_user_messages_and_capped() {
        let f = json!({"kind":"text","name":"a","mime":"x","data":"d"});
        let six: Vec<Value> = (0..6).map(|_| f.clone()).collect();
        assert!(parse_chat(&json!([{"role":"user","content":"x","attachments":six}])).is_none());
        let on_assistant = json!([{"role":"user","content":"a"},{"role":"assistant","content":"b","attachments":[f.clone()]},{"role":"user","content":"c"}]);
        assert!(parse_chat(&on_assistant).is_none());
        assert!(parse_chat(&json!([{"role":"user","content":"x","attachments":[]}])).is_none());
    }

    fn msg(role: Role, text: &str) -> ChatMessage {
        ChatMessage {
            role,
            content: text.into(),
            attachments: None,
        }
    }

    #[test]
    fn trim_drops_oldest_pairs_and_keeps_the_newest() {
        let m = vec![
            msg(Role::User, &"a".repeat(30)),
            msg(Role::Assistant, &"b".repeat(30)),
            msg(Role::User, &"c".repeat(30)),
        ];
        let t = trim_chat(&m, 50);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].content, "c".repeat(30));
        assert_eq!(trim_chat(&m, 1000).len(), 3);
        assert_eq!(trim_chat(&m[2..], 1).len(), 1);
    }

    #[test]
    fn old_images_become_a_note_but_text_files_stay() {
        let img = Attachment {
            kind: AttachmentKind::Image,
            name: "p.png".into(),
            mime: "image/png".into(),
            data: PNG.into(),
        };
        let txt = Attachment {
            kind: AttachmentKind::Text,
            name: "n.txt".into(),
            mime: "text/plain".into(),
            data: "notes".into(),
        };
        let m = vec![
            ChatMessage {
                role: Role::User,
                content: "first".into(),
                attachments: Some(vec![img.clone(), txt.clone()]),
            },
            msg(Role::Assistant, "ok"),
            ChatMessage {
                role: Role::User,
                content: "again".into(),
                attachments: Some(vec![img]),
            },
        ];
        let r = build_chat_request(&m);
        let sent = r.messages.unwrap();
        assert_eq!(
            sent[0].content,
            "first\n[Earlier files not shown again: p.png]"
        );
        assert_eq!(sent[0].attachments.as_ref().unwrap().len(), 1);
        assert_eq!(
            sent[2].attachments.as_ref().unwrap()[0].kind,
            AttachmentKind::Image
        );
        assert_eq!(r.text, "again");
        assert!(r.system.starts_with("You are Orbit, a helpful assistant"));
    }

    #[test]
    fn message_parts_put_text_files_first() {
        let txt = Attachment {
            kind: AttachmentKind::Text,
            name: "n.txt".into(),
            mime: "text/plain".into(),
            data: "notes".into(),
        };
        let m = ChatMessage {
            role: Role::User,
            content: "question".into(),
            attachments: Some(vec![txt]),
        };
        let p = message_parts(&m);
        assert_eq!(p.text, "[File: n.txt]\nnotes\n[End of file]\n\nquestion");
        assert!(p.images.is_empty() && p.pdfs.is_empty());
    }
}
