//! Composer frecency-recall autosuggestion strip — mirrors
//! `ui/history_recall.py`.
//!
//! A fish/zsh-style *ghost* line above the composer: while the draft is a plain
//! prefix, it surfaces the single best frecency-ranked prior prompt that
//! completes it. Unlike the Python client (which ranks in-process), the Rust
//! client is a pure protocol client — the app sends `history.query` to serve
//! and feeds the returned best-first `history.list` here; this module only
//! *picks* the ghost from that already-ranked list and renders it.
//!
//! Deliberately distinct from the chronological up-ring, which stays untouched:
//! the ghost never captures an arrow, and no chord opens it. The rendered text
//! is a pure function so it is golden-testable without a live screen.

use crate::protocol::HistoryEntry;

/// Leading label on the ghost line — pins the suggestion to THIS surface so a
/// transcript echo of the same prompt can never be mistaken for the ghost.
pub const RECALL_LABEL: &str = "history recall:";

/// The exact one-line ghost text for `suggestion` (pure; golden-tested).
pub fn render_recall_line(suggestion: &str) -> String {
    format!("{RECALL_LABEL} {suggestion}  \u{b7}  tab accepts")
}

/// Best completion for `prefix` from serve's best-first `entries`: the first
/// whose text is not an exact echo of the draft (serve already frecency-ranked
/// and prefix-filtered). `None` when the prefix is empty or nothing completes.
pub fn suggestion_from_entries(prefix: &str, entries: &[HistoryEntry]) -> Option<String> {
    if prefix.is_empty() {
        return None;
    }
    entries
        .iter()
        .find(|entry| entry.text != prefix)
        .map(|entry| entry.text.clone())
}

/// One-line recall ghost above the composer; hidden when nothing completes.
///
/// Pure state behind the ratatui draw — the app sets the suggestion from a
/// decoded `history.list`, the draw reads [`Self::render_line`].
#[derive(Debug, Default)]
pub struct HistoryRecallStrip {
    suggestion: Option<String>,
}

impl HistoryRecallStrip {
    pub fn new() -> Self {
        HistoryRecallStrip::default()
    }

    pub fn is_open(&self) -> bool {
        self.suggestion.is_some()
    }

    pub fn suggestion(&self) -> Option<&str> {
        self.suggestion.as_deref()
    }

    /// Show `suggestion` as the ghost, or hide the strip when `None`/empty.
    pub fn show(&mut self, suggestion: Option<String>) {
        self.suggestion = suggestion.filter(|text| !text.is_empty());
    }

    /// The rendered ghost line, or `None` when hidden (Python `display=none`).
    pub fn render_line(&self) -> Option<String> {
        self.suggestion.as_deref().map(render_recall_line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str, score: f64, frequency: i64, age: i64) -> HistoryEntry {
        HistoryEntry {
            text: text.to_string(),
            score,
            frequency,
            age,
        }
    }

    #[test]
    fn render_recall_line_is_exact() {
        assert_eq!(
            render_recall_line("deploy the release"),
            "history recall: deploy the release  \u{b7}  tab accepts"
        );
        assert_eq!(RECALL_LABEL, "history recall:");
    }

    #[test]
    fn suggestion_takes_best_first_non_echo() {
        // serve returns best-first; the frequent "deploy" outranks "delete".
        let entries = vec![
            entry("deploy the release", 1.5, 2, 1),
            entry("delete the cache", 1.0, 1, 0),
        ];
        assert_eq!(
            suggestion_from_entries("de", &entries),
            Some("deploy the release".to_string())
        );
    }

    #[test]
    fn suggestion_skips_an_exact_echo_of_the_draft() {
        let entries = vec![entry("status", 1.0, 1, 0), entry("status --v", 0.5, 1, 1)];
        // The draft already equals entries[0]; the ghost is the next completion.
        assert_eq!(
            suggestion_from_entries("status", &entries),
            Some("status --v".to_string())
        );
    }

    #[test]
    fn suggestion_none_for_empty_prefix_or_no_entries() {
        assert_eq!(suggestion_from_entries("", &[]), None);
        assert_eq!(suggestion_from_entries("de", &[]), None);
    }

    #[test]
    fn strip_show_and_hide() {
        let mut strip = HistoryRecallStrip::new();
        assert!(!strip.is_open());
        assert_eq!(strip.render_line(), None);

        strip.show(Some("deploy the release".to_string()));
        assert!(strip.is_open());
        assert_eq!(
            strip.render_line().as_deref(),
            Some("history recall: deploy the release  \u{b7}  tab accepts")
        );

        strip.show(None);
        assert!(!strip.is_open());
        strip.show(Some(String::new())); // empty is treated as hidden
        assert!(!strip.is_open());
    }
}
