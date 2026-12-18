//! Icons a custom ring action can show (#103). Each is the inside of a 24 x 24 SVG drawn with the ring's own line
//! style (no fill, round 1.6 strokes), so the ring, the Stack list and the Settings picker all use one set.

use crate::actions::ActionKind;

pub const ACTION_ICONS: [(&str, &str); 32] = [
    (
        "sparkle",
        r#"<path d="M12 3.5l1.8 5.2 5.2 1.8-5.2 1.8L12 17.5l-1.8-5.2L5 10.5l5.2-1.8z"/><path d="M18.5 15.5l.7 1.8 1.8.7-1.8.7-.7 1.8-.7-1.8-1.8-.7 1.8-.7z"/>"#,
    ),
    (
        "globe",
        r#"<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.4 2.4 3.5 5.3 3.5 8.5s-1.1 6.1-3.5 8.5c-2.4-2.4-3.5-5.3-3.5-8.5s1.1-6.1 3.5-8.5z"/>"#,
    ),
    (
        "app",
        r#"<rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><path d="M3.5 9h17M7 6.8h.01M9.5 6.8h.01"/>"#,
    ),
    (
        "keyboard",
        r#"<rect x="2.5" y="6" width="19" height="12" rx="2.5"/><path d="M6 9.5h.01M9 9.5h.01M12 9.5h.01M15 9.5h.01M18 9.5h.01M6.5 12.5h.01M17.5 12.5h.01M8 15h8"/>"#,
    ),
    (
        "folder",
        r#"<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>"#,
    ),
    (
        "file",
        r#"<path d="M6.5 3.5h7l4.5 4.5v12.5h-11.5z"/><path d="M13.5 3.5V8H18M9 13h6M9 16.5h6"/>"#,
    ),
    (
        "terminal",
        r#"<rect x="3" y="4.5" width="18" height="15" rx="2.5"/><path d="M7 10l3 2.5-3 2.5M12.5 15.5h4.5"/>"#,
    ),
    (
        "code",
        r#"<path d="M8.5 7.5L4 12l4.5 4.5M15.5 7.5L20 12l-4.5 4.5M13.5 5l-3 14"/>"#,
    ),
    (
        "search",
        r#"<circle cx="10.5" cy="10.5" r="6"/><path d="M15 15l5 5"/>"#,
    ),
    (
        "mail",
        r#"<rect x="3" y="5.5" width="18" height="13" rx="2.5"/><path d="M3.5 7l8.5 6 8.5-6"/>"#,
    ),
    (
        "chat",
        r#"<path d="M4 6.5a2.5 2.5 0 0 1 2.5-2.5h11A2.5 2.5 0 0 1 20 6.5v8a2.5 2.5 0 0 1-2.5 2.5H10l-4.5 3.5V17H6.5A2.5 2.5 0 0 1 4 14.5z"/>"#,
    ),
    (
        "calendar",
        r#"<rect x="3.5" y="5" width="17" height="15.5" rx="2.5"/><path d="M3.5 10h17M8 3v4M16 3v4"/>"#,
    ),
    (
        "camera",
        r#"<path d="M3.5 8.5a2 2 0 0 1 2-2h2.5L9.5 4.5h5L16 6.5h2.5a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/><circle cx="12" cy="13" r="3.5"/>"#,
    ),
    (
        "image",
        r#"<rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><circle cx="9" cy="9.5" r="1.6"/><path d="M4 17l5-4.5 4 3.5 3-2.5 4 3.5"/>"#,
    ),
    ("play", r#"<path d="M7.5 4.8v14.4L19 12z"/>"#),
    ("next", r#"<path d="M5.5 5.5v13l9-6.5zM18.5 5.5v13"/>"#),
    ("previous", r#"<path d="M18.5 5.5v13l-9-6.5zM5.5 5.5v13"/>"#),
    (
        "volume",
        r#"<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>"#,
    ),
    (
        "mute",
        r#"<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M15.5 9.5l5 5M20.5 9.5l-5 5"/>"#,
    ),
    (
        "desktop",
        r#"<rect x="3" y="4" width="18" height="12.5" rx="2"/><path d="M9 20.5h6M12 16.5v4"/>"#,
    ),
    (
        "windows",
        r#"<rect x="4" y="4" width="7" height="7" rx="1.2"/><rect x="13" y="4" width="7" height="7" rx="1.2"/><rect x="4" y="13" width="7" height="7" rx="1.2"/><rect x="13" y="13" width="7" height="7" rx="1.2"/>"#,
    ),
    (
        "lock",
        r#"<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8 10.5V8a4 4 0 0 1 8 0v2.5"/>"#,
    ),
    (
        "settings",
        r#"<circle cx="12" cy="12" r="3"/><path d="M12 3.5v2.5M12 18v2.5M3.5 12H6M18 12h2.5M6 6l1.8 1.8M16.2 16.2L18 18M6 18l1.8-1.8M16.2 7.8L18 6"/>"#,
    ),
    (
        "copy",
        r#"<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7.5a2 2 0 0 0 2 2h2.5"/>"#,
    ),
    (
        "paste",
        r#"<rect x="5" y="5" width="14" height="15.5" rx="2"/><path d="M9 5V3.5h6V5M9 11h6M9 14.5h4"/>"#,
    ),
    (
        "undo",
        r#"<path d="M8.5 5.5L4 10l4.5 4.5"/><path d="M4 10h10a6 6 0 0 1 0 12h-2"/>"#,
    ),
    (
        "refresh",
        r#"<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3"/><path d="M19.5 4.5v4.5H15"/>"#,
    ),
    (
        "save",
        r#"<path d="M4.5 6.5a2 2 0 0 1 2-2h9l4 4v9a2 2 0 0 1-2 2h-11a2 2 0 0 1-2-2z"/><path d="M8 4.5v4h7v-4M8 19.5v-5h8v5"/>"#,
    ),
    (
        "star",
        r#"<path d="M12 3.8l2.5 5.2 5.7.8-4.1 4 1 5.7-5.1-2.7-5.1 2.7 1-5.7-4.1-4 5.7-.8z"/>"#,
    ),
    (
        "heart",
        r#"<path d="M12 19.5s-7.5-4.6-7.5-10A4 4 0 0 1 12 7a4 4 0 0 1 7.5 2.5c0 5.4-7.5 10-7.5 10z"/>"#,
    ),
    (
        "bolt",
        r#"<path d="M13 3L5.5 13.5H12L11 21l7.5-10.5H12z"/>"#,
    ),
    (
        "link",
        r#"<path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1.2 1.2"/><path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1.2-1.2"/>"#,
    ),
];

/// The icon an action shows when the user picked none: one per type.
pub fn default_icon(kind: ActionKind) -> &'static str {
    match kind {
        ActionKind::Prompt => "sparkle",
        ActionKind::Website => "globe",
        ActionKind::App => "app",
        ActionKind::Keys => "keyboard",
    }
}

/// The SVG inside of an icon id, if it is one of ours.
pub fn svg(id: &str) -> Option<&'static str> {
    ACTION_ICONS.iter().find(|(i, _)| *i == id).map(|(_, s)| *s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_unique_and_every_type_has_one() {
        let mut ids: Vec<&str> = ACTION_ICONS.iter().map(|(i, _)| *i).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), ACTION_ICONS.len());
        for k in [
            ActionKind::Prompt,
            ActionKind::Website,
            ActionKind::App,
            ActionKind::Keys,
        ] {
            assert!(svg(default_icon(k)).is_some());
        }
        // Only drawing elements: nothing a page could run.
        for (_, s) in ACTION_ICONS {
            assert!(!s.contains("<script") && !s.contains(" on"), "{s}");
            assert!(s.starts_with('<') && s.ends_with("/>"));
        }
    }
}
