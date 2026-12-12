//! The local result log (opt-in). Ported from `history-core.ts`.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub at: i64,
    pub action: String,
    pub provider: String,
    pub input: String,
    pub output: String,
}

pub const MAX_ENTRIES: usize = 200;
pub const HISTORY_DAYS: i64 = 7;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Drops entries older than `days`. Returns None when nothing is old, so callers can skip a rewrite.
pub fn prune_old(list: &[HistoryEntry], now: i64, days: i64) -> Option<Vec<HistoryEntry>> {
    let next: Vec<HistoryEntry> = list
        .iter()
        .filter(|e| now - e.at <= days * DAY_MS)
        .cloned()
        .collect();
    (next.len() != list.len()).then_some(next)
}

/// Newest first, capped.
pub fn push_entry(list: &[HistoryEntry], entry: HistoryEntry, max: usize) -> Vec<HistoryEntry> {
    let mut v = vec![entry];
    v.extend_from_slice(list);
    v.truncate(max);
    v
}

/// Case-insensitive match on action, provider, input and output. Blank query keeps everything.
pub fn filter_entries(list: &[HistoryEntry], query: &str) -> Vec<HistoryEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return list.to_vec();
    }
    list.iter()
        .filter(|e| {
            [&e.action, &e.provider, &e.input, &e.output]
                .iter()
                .any(|s| s.to_lowercase().contains(&q))
        })
        .cloned()
        .collect()
}

/// Removes the entry with this timestamp (first match only). None when nothing matches.
pub fn delete_entry(list: &[HistoryEntry], at: i64) -> Option<Vec<HistoryEntry>> {
    let i = list.iter().position(|e| e.at == at)?;
    let mut v = list.to_vec();
    v.remove(i);
    Some(v)
}

/// Entries of a loosely typed file; anything malformed is dropped.
pub fn parse_history(raw: &Value) -> Vec<HistoryEntry> {
    let Some(a) = raw.as_array() else {
        return vec![];
    };
    a.iter()
        .filter_map(|e| serde_json::from_value::<HistoryEntry>(e.clone()).ok())
        .take(MAX_ENTRIES)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn e(at: i64, input: &str) -> HistoryEntry {
        HistoryEntry {
            at,
            action: "fix".into(),
            provider: "gemini".into(),
            input: input.into(),
            output: "OUT".into(),
        }
    }

    #[test]
    fn prunes_only_old_entries() {
        let now = 10 * DAY_MS;
        let list = vec![e(now, "new"), e(now - 8 * DAY_MS, "old")];
        assert_eq!(
            prune_old(&list, now, HISTORY_DAYS).unwrap(),
            vec![e(now, "new")]
        );
        assert!(prune_old(&[e(now, "x")], now, HISTORY_DAYS).is_none());
        assert!(prune_old(&[e(now - 7 * DAY_MS, "edge")], now, HISTORY_DAYS).is_none());
    }

    #[test]
    fn push_is_newest_first_and_capped() {
        let list: Vec<_> = (0..3).map(|i| e(i, "x")).collect();
        let v = push_entry(&list, e(9, "n"), 3);
        assert_eq!(v.iter().map(|x| x.at).collect::<Vec<_>>(), vec![9, 0, 1]);
    }

    #[test]
    fn filter_is_case_insensitive_across_fields() {
        let list = vec![e(1, "Hello"), e(2, "world")];
        assert_eq!(filter_entries(&list, " HELLO ").len(), 1);
        assert_eq!(filter_entries(&list, "out").len(), 2);
        assert_eq!(filter_entries(&list, "  ").len(), 2);
        assert_eq!(filter_entries(&list, "gemini").len(), 2);
        assert!(filter_entries(&list, "zzz").is_empty());
    }

    #[test]
    fn delete_removes_first_match_only() {
        let list = vec![e(1, "a"), e(1, "b"), e(2, "c")];
        let v = delete_entry(&list, 1).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].input, "b");
        assert!(delete_entry(&list, 99).is_none());
    }

    #[test]
    fn parse_drops_malformed_entries() {
        let raw = json!([{"at":1,"action":"a","provider":"p","input":"i","output":"o"}, {"at":"x"}, 5, null]);
        assert_eq!(parse_history(&raw).len(), 1);
        assert!(parse_history(&json!({})).is_empty());
    }
}
