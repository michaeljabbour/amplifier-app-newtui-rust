//! Prompt-stash: save/restore in-progress draft prompts (HGT from opencode).
//!
//! Behavioral-equivalence port of the Python `model/prompt_stash.py` (which
//! itself re-expresses the opencode `prompt/stash.tsx` + `dialog-stash.tsx`
//! *contract* — no donor source copied). The capability: a user mid-typing
//! stashes the draft (the composer clears) and later recalls it — the most
//! recent (LIFO `pop`) or a specific one picked from the list.
//!
//! Pure domain state: no ratatui, no protocol. The store, the JSONL serde and
//! the list renderer are unit-testable in isolation; the *when* of
//! stash/recall (keybind, command, composer clear) lives in `ui/` + `app.rs`.

use serde::{Deserialize, Serialize};

use crate::model::blocks::{Segment, StyleToken};

/// Bound on the stash (donor `MAX_STASH_ENTRIES`); newest kept on overflow.
pub const MAX_STASH_ENTRIES: usize = 50;

/// List preview: first line truncated to 50 chars (donor `getStashPreview`).
pub const STASH_PREVIEW_LIMIT: usize = 50;

/// One stashed draft: the raw text plus the wall-clock it was stashed at.
///
/// `stamped_at` is fractional epoch seconds (the donor's `timestamp`), driving
/// the relative-age label; `0.0` in pure tests keeps age rendering stable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StashEntry {
    pub text: String,
    #[serde(default)]
    pub stamped_at: f64,
}

impl StashEntry {
    pub fn new(text: impl Into<String>, stamped_at: f64) -> Self {
        Self {
            text: text.into(),
            stamped_at,
        }
    }
}

/// A bounded LIFO stack of draft prompts (donor `usePromptStash`).
///
/// Storage order is oldest → newest (`entries`); `pop` removes the most
/// recent; `recall` addresses an entry by its 1-based **newest-first** display
/// index (the order `/stashes` lists them). Over-cap pushes drop the oldest,
/// matching the donor's `slice(-MAX_STASH_ENTRIES)`.
#[derive(Clone, Debug)]
pub struct PromptStash {
    entries: Vec<StashEntry>,
    max: usize,
}

impl Default for PromptStash {
    fn default() -> Self {
        Self::new()
    }
}

impl PromptStash {
    pub fn new() -> Self {
        Self::with_max(MAX_STASH_ENTRIES)
    }

    pub fn with_max(max: usize) -> Self {
        Self {
            entries: Vec::new(),
            max: max.max(1),
        }
    }

    /// Build from stored entries (oldest → newest), trimmed to the cap.
    pub fn from_entries(entries: Vec<StashEntry>) -> Self {
        let mut stash = Self::new();
        stash.entries = entries;
        stash.trim();
        stash
    }

    /// All entries, oldest → newest (donor `list()` order).
    pub fn entries(&self) -> &[StashEntry] {
        &self.entries
    }

    pub fn count(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Stash `text` (donor `push`); `None` for an empty/blank draft.
    ///
    /// The donor's stash command is enabled only when the composer input is
    /// non-empty, so a blank draft is never stashed.
    pub fn push(&mut self, text: &str, now: f64) -> Option<&StashEntry> {
        if text.trim().is_empty() {
            return None;
        }
        self.entries.push(StashEntry::new(text, now));
        self.trim();
        self.entries.last()
    }

    /// Remove and return the most-recent entry — LIFO (donor `pop`).
    pub fn pop(&mut self) -> Option<StashEntry> {
        self.entries.pop()
    }

    /// Remove and return the entry at `display_index` (1-based, newest-first).
    ///
    /// `1` is the most recent (same as `pop`); out-of-range → `None`.
    pub fn recall(&mut self, display_index: usize) -> Option<StashEntry> {
        let storage_index = self.storage_index(display_index)?;
        Some(self.entries.remove(storage_index))
    }

    fn storage_index(&self, display_index: usize) -> Option<usize> {
        if display_index < 1 || display_index > self.entries.len() {
            return None;
        }
        Some(self.entries.len() - display_index)
    }

    fn trim(&mut self) {
        if self.entries.len() > self.max {
            let overflow = self.entries.len() - self.max;
            self.entries.drain(..overflow);
        }
    }
}

// -- JSONL serde (donor disk format; pure, ready for a durable store) --------

/// Parse the donor's `prompt-stash.jsonl` (one JSON entry per line).
///
/// Malformed lines are dropped (donor parity: `JSON.parse` in a try), and the
/// result is capped to the most-recent `MAX_STASH_ENTRIES`.
pub fn parse_stash_jsonl(text: &str) -> Vec<StashEntry> {
    let mut parsed: Vec<StashEntry> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter_map(|line| serde_json::from_str::<StashEntry>(line).ok())
        .collect();
    if parsed.len() > MAX_STASH_ENTRIES {
        parsed.drain(..parsed.len() - MAX_STASH_ENTRIES);
    }
    parsed
}

/// Render entries as JSONL (empty string for no entries — donor parity).
pub fn serialize_stash(entries: &[StashEntry]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for entry in entries {
        out.push_str(&serde_json::to_string(entry).expect("StashEntry serializes"));
        out.push('\n');
    }
    out
}

// -- pure renderers -----------------------------------------------------------

/// First line, trimmed, truncated to `limit` chars (donor `getStashPreview`).
pub fn stash_preview(text: &str, limit: usize) -> String {
    let first_line = text.split('\n').next().unwrap_or("").trim();
    let chars: Vec<char> = first_line.chars().collect();
    if chars.len() <= limit {
        return first_line.to_string();
    }
    let head: String = chars[..limit.saturating_sub(1)].iter().collect();
    format!("{head}…")
}

/// Donor `getRelativeTime` ladder (`just now` / `Nm` / `Nh` / `Nd`).
///
/// The donor shows an absolute datetime beyond a week; we keep the pure
/// function deterministic with `Nd ago` (in-session ages are `just now`).
pub fn format_relative_age(delta_seconds: f64) -> String {
    let seconds = delta_seconds.max(0.0) as u64;
    if seconds < 60 {
        return "just now".to_string();
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes}m ago");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours}h ago");
    }
    let days = hours / 24;
    format!("{days}d ago")
}

/// Styled `Answer` spans for `/stashes` — newest first (donor `.toReversed`).
///
/// Each row: `N. <preview>  ·  <age>[  ·  ~K lines]`. Pure: `now` is injected
/// so a golden/behavioral pin is stable.
pub fn stash_list_spans(entries: &[StashEntry], now: f64) -> Vec<Segment> {
    if entries.is_empty() {
        return vec![Segment {
            style_token: StyleToken::Dimmer,
            ..Segment::new("  no stashed drafts · nothing to restore\n")
        }];
    }
    let mut spans = vec![
        Segment {
            style_token: StyleToken::Bright,
            bold: true,
            ..Segment::new("Stashed drafts")
        },
        Segment {
            style_token: StyleToken::Dim,
            ..Segment::new(format!(
                "  ·  {} saved · /unstash <n> restores one\n",
                entries.len()
            ))
        },
    ];
    for (offset, entry) in entries.iter().rev().enumerate() {
        let number = offset + 1;
        let age = format_relative_age(now - entry.stamped_at);
        let line_count = entry.text.matches('\n').count() + 1;
        let multiline = if line_count > 1 {
            format!("  ·  ~{line_count} lines")
        } else {
            String::new()
        };
        spans.push(Segment {
            style_token: StyleToken::Dim,
            ..Segment::new(format!("  {number}. "))
        });
        spans.push(Segment {
            style_token: StyleToken::Teal,
            ..Segment::new(stash_preview(&entry.text, STASH_PREVIEW_LIMIT))
        });
        spans.push(Segment {
            style_token: StyleToken::Dim,
            ..Segment::new(format!("  ·  {age}{multiline}\n"))
        });
    }
    spans
}

/// Plain-text join of [`stash_list_spans`] (the behavioral pin surface).
pub fn render_stash_list(entries: &[StashEntry], now: f64) -> String {
    stash_list_spans(entries, now)
        .into_iter()
        .map(|span| span.text)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- store ----------------------------------------------------------------

    /// Pins the Python `test_push_pop_is_lifo`.
    #[test]
    fn test_push_pop_is_lifo() {
        let mut stash = PromptStash::new();
        stash.push("first", 1.0);
        stash.push("second", 2.0);
        assert_eq!(stash.count(), 2);
        assert_eq!(stash.pop().unwrap().text, "second"); // most-recent first
        assert_eq!(stash.pop().unwrap().text, "first");
        assert!(stash.is_empty());
        assert!(stash.pop().is_none()); // empty pop is a no-op
    }

    /// Pins `test_blank_draft_is_never_stashed`.
    #[test]
    fn test_blank_draft_is_never_stashed() {
        let mut stash = PromptStash::new();
        assert!(stash.push("   \n\t ", 0.0).is_none());
        assert!(stash.is_empty());
    }

    /// Pins `test_recall_by_newest_first_display_index`.
    #[test]
    fn test_recall_by_newest_first_display_index() {
        let mut stash = PromptStash::new();
        stash.push("oldest", 1.0);
        stash.push("middle", 2.0);
        stash.push("newest", 3.0);
        assert_eq!(stash.recall(2).unwrap().text, "middle"); // 1==newest, 3==oldest
        assert_eq!(stash.count(), 2);
        assert!(stash.recall(99).is_none());
        assert!(stash.recall(0).is_none());
        let remaining: Vec<&str> = stash.entries().iter().map(|e| e.text.as_str()).collect();
        assert_eq!(remaining, ["oldest", "newest"]);
    }

    /// Pins `test_cap_keeps_most_recent`.
    #[test]
    fn test_cap_keeps_most_recent() {
        let mut stash = PromptStash::new();
        for i in 0..MAX_STASH_ENTRIES + 10 {
            stash.push(&format!("draft {i}"), i as f64);
        }
        assert_eq!(stash.count(), MAX_STASH_ENTRIES);
        assert_eq!(stash.entries().first().unwrap().text, "draft 10"); // oldest dropped
        assert_eq!(
            stash.entries().last().unwrap().text,
            format!("draft {}", MAX_STASH_ENTRIES + 9)
        );
    }

    // -- serde ----------------------------------------------------------------

    /// Pins `test_serialize_then_parse_round_trips` + empty.
    #[test]
    fn test_serialize_then_parse_round_trips() {
        let entries = vec![
            StashEntry::new("alpha", 1.5),
            StashEntry::new("beta\nline", 2.0),
        ];
        let text = serialize_stash(&entries);
        assert!(text.ends_with('\n'));
        assert_eq!(parse_stash_jsonl(&text), entries);
        assert_eq!(serialize_stash(&[]), "");
    }

    /// Pins `test_parse_drops_malformed_lines`.
    #[test]
    fn test_parse_drops_malformed_lines() {
        let raw = [
            r#"{"text": "keep me", "stamped_at": 3.0}"#,
            "not json at all",
            r#"{"no_text_field": 1}"#,
            "[1, 2, 3]",
            "   ",
            r#"{"text": "also kept"}"#,
        ]
        .join("\n");
        let parsed = parse_stash_jsonl(&raw);
        let texts: Vec<&str> = parsed.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["keep me", "also kept"]);
        assert_eq!(parsed[1].stamped_at, 0.0); // missing stamp defaults
    }

    /// Pins `test_parse_caps_to_max`.
    #[test]
    fn test_parse_caps_to_max() {
        let raw = (0..MAX_STASH_ENTRIES + 5)
            .map(|i| format!(r#"{{"text": "d{i}"}}"#))
            .collect::<Vec<_>>()
            .join("\n");
        let parsed = parse_stash_jsonl(&raw);
        assert_eq!(parsed.len(), MAX_STASH_ENTRIES);
        assert_eq!(parsed.last().unwrap().text, format!("d{}", MAX_STASH_ENTRIES + 4));
    }

    // -- render ---------------------------------------------------------------

    /// Pins `test_preview_first_line_trimmed_and_truncated`.
    #[test]
    fn test_preview_first_line_trimmed_and_truncated() {
        assert_eq!(stash_preview("  hello there  \nsecond line", 50), "hello there");
        let preview = stash_preview(&"x".repeat(80), 50);
        assert_eq!(preview.chars().count(), 50);
        assert!(preview.ends_with('…'));
    }

    /// Pins `test_relative_age_ladder`.
    #[test]
    fn test_relative_age_ladder() {
        assert_eq!(format_relative_age(5.0), "just now");
        assert_eq!(format_relative_age(120.0), "2m ago");
        assert_eq!(format_relative_age(3.0 * 3600.0), "3h ago");
        assert_eq!(format_relative_age(2.0 * 86400.0), "2d ago");
        assert_eq!(format_relative_age(-10.0), "just now"); // clock skew clamps
    }

    /// Behavioral pin of the list renderer (mirrors the Python golden
    /// `tests/goldens/stash_list.txt`, same fixed entries + now).
    #[test]
    fn test_render_stash_list_matches_expected() {
        let entries = vec![
            StashEntry::new("first stashed draft", 10000.0 - 3.0 * 3600.0),
            StashEntry::new("a multiline draft\nsecond line\nthird line", 10000.0 - 120.0),
            StashEntry::new(
                "a very long single line draft that should be truncated to fifty chars",
                10000.0 - 5.0,
            ),
        ];
        let expected = concat!(
            "Stashed drafts  ·  3 saved · /unstash <n> restores one\n",
            "  1. a very long single line draft that should be trun…  ·  just now\n",
            "  2. a multiline draft  ·  2m ago  ·  ~3 lines\n",
            "  3. first stashed draft  ·  3h ago\n",
        );
        assert_eq!(render_stash_list(&entries, 10000.0), expected);
    }

    #[test]
    fn test_render_empty_is_a_dimmer_notice_line() {
        assert!(render_stash_list(&[], 0.0).contains("no stashed drafts"));
    }
}
