//! Needs-you block rendering + focused-lane banner helpers (DESIGN-SPEC §7/§8).
//!
//! Port of `ui/needs_you.py`. The needs-you list renders
//! transcript-block-style (it is printed into the transcript flow on
//! ctrl-y / footer-badge click, not a modal):
//!
//! - Header (orange): `· Needs you  N deferred decision`
//! - One numbered row per deferred decision: orange number + fg question +
//!   inline actionable chips like `[yes · push to fork]` (green on
//!   bg-tab). Activating a chip yields a [`DecisionTaken`]; the app then
//!   logs the `Applying decision: …` narration and clears the footer
//!   badge.
//!
//! Also provides the focused-lane banner line helper (spec §8): the bright
//! `focused: <name>` prefix plus the dim
//! `· subagent of <parent> · own context window · results report back to
//! parent · esc back` tail.
//!
//! Ratatui adaptation: the Textual widgets (`_NeedsYouHeader`,
//! `_ChoiceChip`, `_DecisionText`, `_DecisionRow`, `NeedsYouList`) become
//! pure segment production plus a [`NeedsYouList`] state holder. Widget
//! mechanics — mounting, message pumps, CSS, mouse hit-testing — are the
//! app-assembly layer's job: it maps a click on a chip's screen region to
//! [`NeedsYouList::activate_chip`] (or a click anywhere else on the row to
//! [`NeedsYouList::activate_row`]) and dispatches the returned
//! [`DecisionTaken`].

use crate::model::blocks::{
    NeedsYouBlock, NeedsYouChoice, NeedsYouEntry, Segment, StyleToken, GLYPH_CHECKBOX_CHECKED,
    GLYPH_CHECKBOX_EMPTY,
};
use ratatui::text::Span;
use std::collections::{HashMap, HashSet};

/// Terminal cell width of `s` (Python: `rich.cells.cell_len`).
fn cell_len(s: &str) -> usize {
    Span::raw(s).width()
}

/// Header text: `Needs you  N deferred decision` (spec §7, verbatim).
pub fn needs_you_header(count: usize) -> String {
    format!("Needs you  {count} deferred decision")
}

/// The full header line including the leading `· ` marker.
pub fn needs_you_header_line(count: usize) -> String {
    format!("· {}", needs_you_header(count))
}

/// The orange row-number prefix: `  1 ` (two-space indent, mockup).
pub fn decision_number_text(number: usize) -> String {
    format!("  {number} ")
}

/// Inline chip text: `[<label>]` e.g. `[yes · push to fork]`.
pub fn chip_text(choice: &NeedsYouChoice) -> String {
    format!("[{}]", choice.label)
}

/// Multi-select chip: `[✓ label]` when picked, `[☐ label]` otherwise
/// (donor question.tsx checkbox affordance).
pub fn multi_chip_text(choice: &NeedsYouChoice, selected: bool) -> String {
    let box_ = if selected {
        GLYPH_CHECKBOX_CHECKED
    } else {
        GLYPH_CHECKBOX_EMPTY
    };
    format!("[{box_} {}]", choice.label)
}

/// Donor multi-select prompt suffix appended to the question.
pub fn select_all_hint() -> &'static str {
    " (select all that apply)"
}

/// The multi-select finalize chip: `[submit N]` (`[submit]` at 0).
pub fn submit_chip_text(count: usize) -> String {
    if count > 0 {
        format!("[submit {count}]")
    } else {
        "[submit]".to_string()
    }
}

/// The free-text affordance line (donor "Type your own answer").
pub fn custom_answer_line() -> &'static str {
    "      + type your own answer"
}

/// One dim per-option help line: `      <label> · <description>`.
pub fn option_description_line(choice: &NeedsYouChoice) -> String {
    format!("      {} · {}", choice.label, choice.description)
}

/// The submitted multi-select answer: labels comma-joined (matches the
/// backend `question` tool's `format_output` for multi-select).
pub fn multi_answer(labels: &[String]) -> String {
    labels.join(", ")
}

/// Narration logged when a decision is acted on: `Applying decision: …`.
pub fn applying_decision_line(detail: &str) -> String {
    format!("Applying decision: {detail}")
}

/// The dim WHY line under a decision row: `    why · <reason>`.
///
/// The governance escalation reason gets its own line (deferred-decision
/// UX) instead of being inlined into the question row.
pub fn decision_why_line(reason: &str) -> String {
    format!("    why · {reason}")
}

/// (bright bold prefix, dim tail) of the focused-lane banner (spec §8).
pub fn focused_lane_banner_parts(name: &str, parent_session: &str) -> (String, String) {
    (
        format!("focused: {name} "),
        format!(
            "· subagent of {parent_session} · own context window \
             · results report back to parent · esc back"
        ),
    )
}

/// The full focused-lane banner line as plain text.
pub fn focused_lane_banner(name: &str, parent_session: &str) -> String {
    let (prefix, tail) = focused_lane_banner_parts(name, parent_session);
    format!("{prefix}{tail}")
}

/// Orange `· Needs you  N deferred decision` header line (was `_NeedsYouHeader`).
pub fn header_segments(count: usize) -> Vec<Segment> {
    vec![Segment {
        style_token: StyleToken::Orange,
        ..Segment::new(needs_you_header_line(count))
    }]
}

/// One actionable chip: `[<label>]` green on bg-tab (was `_ChoiceChip`).
pub fn chip_segment(choice: &NeedsYouChoice) -> Segment {
    Segment {
        style_token: StyleToken::Green,
        bg_token: Some(StyleToken::BgTab),
        ..Segment::new(chip_text(choice))
    }
}

/// Orange number + fg question (+ dim reason) segments of one decision row
/// (was `_DecisionText.render`).
pub fn decision_text_segments(entry: &NeedsYouEntry, number: usize) -> Vec<Segment> {
    let mut segments = vec![Segment {
        style_token: StyleToken::Orange,
        ..Segment::new(decision_number_text(number))
    }];
    let question = entry.question.as_str();
    let highlight = entry.highlight.as_str();
    if let Some(at) = (!highlight.is_empty())
        .then(|| question.find(highlight))
        .flatten()
    {
        // Mockup: 'Push to fork ' fg + 'mj/waypoint' teal + ' instead?' fg.
        let before = &question[..at];
        let after = &question[at + highlight.len()..];
        if !before.is_empty() {
            segments.push(Segment::new(before));
        }
        segments.push(Segment {
            style_token: StyleToken::Teal,
            ..Segment::new(highlight)
        });
        if !after.is_empty() {
            segments.push(Segment::new(after));
        }
    } else {
        segments.push(Segment::new(question));
    }
    if entry.multiple {
        segments.push(Segment {
            style_token: StyleToken::Dim,
            ..Segment::new(select_all_hint())
        });
    }
    segments
}

/// The cells one decision row needs to fit its text plus every inline chip
/// (each chip carries a 2-cell left margin), mirroring
/// `_DecisionRow._update_wrap`'s arithmetic.
pub fn decision_row_needed_width(entry: &NeedsYouEntry, number: usize) -> usize {
    let mut needed = cell_len(&decision_number_text(number)) + cell_len(&entry.question);
    if entry.multiple {
        needed += cell_len(select_all_hint());
    }
    // each chip carries ``margin-left: 2``
    needed += entry
        .choices
        .iter()
        .map(|choice| {
            let text = if entry.multiple {
                multi_chip_text(choice, false)
            } else {
                chip_text(choice)
            };
            cell_len(&text) + 2
        })
        .sum::<usize>();
    if entry.multiple {
        needed += cell_len(&submit_chip_text(0)) + 2; // the finalize chip
    }
    needed
}

/// Whether the row must drop its chips onto their own lines at `width`.
///
/// Mirrors the mockup's showNeedsYou row (normal HTML flow — it wraps, so
/// chips never clip) and the ApprovalBar `-wrapped` treatment: every chip
/// stays visible and clickable at narrow terminal widths (spec §7 inline
/// actionable chips, §12 mouse click targets). Python's `_update_wrap`
/// no-ops at width <= 0 (keeps the previous class); here `width == 0`
/// simply reports `true` and callers pass real container widths.
pub fn decision_row_wraps(entry: &NeedsYouEntry, number: usize, width: usize) -> bool {
    decision_row_needed_width(entry, number) > width
}

/// What one rendered needs-you line responds to when clicked (the Rust
/// stand-in for Textual's per-row widget hit-testing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineTarget {
    /// Header / WHY line — not a click target.
    None,
    /// A decision row; `chips` are inline `(start_cell, end_cell,
    /// chip_index)` spans (empty when the row wrapped its chips).
    Row {
        decision_id: String,
        chips: Vec<(usize, usize, usize)>,
    },
    /// A wrapped chip on its own line.
    Chip {
        decision_id: String,
        chip_index: usize,
    },
}

/// The human acted on a deferred decision chip (was `NeedsYouList.DecisionTaken`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionTaken {
    pub item_id: String,
    pub choice: String,
}

impl DecisionTaken {
    pub fn new(item_id: impl Into<String>, choice: impl Into<String>) -> Self {
        Self {
            item_id: item_id.into(),
            choice: choice.into(),
        }
    }
}

/// Transcript-block-style needs-you list (DESIGN-SPEC §7).
///
/// Feed it a [`NeedsYouBlock`] via [`NeedsYouList::update_block`]. Chip
/// activation (or [`NeedsYouList::take_decision`] for keyboard paths)
/// yields a [`DecisionTaken`]; the app applies the answer, logs
/// `Applying decision: …` and clears the footer badge.
#[derive(Clone, Debug, Default)]
pub struct NeedsYouList {
    block: Option<NeedsYouBlock>,
    /// Per-decision multi-select picks (option indices toggled on but not yet
    /// submitted). Empty for single-select decisions.
    selected: HashMap<String, HashSet<usize>>,
}

impl NeedsYouList {
    pub fn new(block: Option<NeedsYouBlock>) -> Self {
        Self {
            block,
            selected: HashMap::new(),
        }
    }

    /// Whether option `index` of `decision_id` is currently toggled on.
    pub fn is_selected(&self, decision_id: &str, index: usize) -> bool {
        self.selected
            .get(decision_id)
            .is_some_and(|set| set.contains(&index))
    }

    /// Flip a multi-select choice in/out of the pending selection (no-op for a
    /// single-select decision or an out-of-range index).
    pub fn toggle_choice(&mut self, decision_id: &str, index: usize) {
        let is_multi = self
            .entry(decision_id)
            .is_some_and(|e| e.multiple && index < e.choices.len());
        if !is_multi {
            return;
        }
        let set = self.selected.entry(decision_id.to_string()).or_default();
        if !set.insert(index) {
            set.remove(&index);
        }
    }

    /// The labels currently toggled on for `decision_id`, in option order.
    pub fn selected_labels(&self, decision_id: &str) -> Vec<String> {
        let entry = match self.entry(decision_id) {
            Some(entry) => entry,
            None => return Vec::new(),
        };
        entry
            .choices
            .iter()
            .enumerate()
            .filter(|(i, _)| self.is_selected(decision_id, *i))
            .map(|(_, choice)| choice.label.clone())
            .collect()
    }

    /// Finalize a multi-select decision as one comma-joined answer (`None`
    /// when nothing is picked -- the donor requires an explicit pick+submit).
    pub fn submit_selection(&self, decision_id: &str) -> Option<DecisionTaken> {
        let labels = self.selected_labels(decision_id);
        if labels.is_empty() {
            return None;
        }
        Some(DecisionTaken::new(decision_id, multi_answer(&labels)))
    }

    pub fn block(&self) -> Option<&NeedsYouBlock> {
        self.block.as_ref()
    }

    /// The exact header line currently displayed (empty when no block).
    pub fn header_text(&self) -> String {
        match &self.block {
            None => String::new(),
            Some(block) => needs_you_header_line(block.items.len()),
        }
    }

    /// Replace the rendered decision list.
    pub fn update_block(&mut self, block: NeedsYouBlock) {
        self.block = Some(block);
    }

    /// Numbered rows currently displayed (numbering starts at 1).
    pub fn rows(&self) -> Vec<(usize, &NeedsYouEntry)> {
        match &self.block {
            None => Vec::new(),
            Some(block) => block
                .items
                .iter()
                .enumerate()
                .map(|(i, e)| (i + 1, e))
                .collect(),
        }
    }

    /// Programmatic chip activation (keyboard/number paths).
    pub fn take_decision(
        &self,
        item_id: impl Into<String>,
        choice: impl Into<String>,
    ) -> DecisionTaken {
        DecisionTaken::new(item_id, choice)
    }

    /// Chip click: acts with THAT chip's answer (was `_ChoiceChip.on_click`).
    pub fn activate_chip(&self, decision_id: &str, chip_index: usize) -> Option<DecisionTaken> {
        let entry = self.entry(decision_id)?;
        let choice = entry.choices.get(chip_index)?;
        Some(DecisionTaken::new(&entry.decision_id, &choice.answer))
    }

    /// Row click: clicking anywhere on the row acts on THIS decision — its
    /// first choice; the header is not a click target (mockup showNeedsYou,
    /// was `_DecisionRow.on_click`).
    pub fn activate_row(&self, decision_id: &str) -> Option<DecisionTaken> {
        let entry = self.entry(decision_id)?;
        let first = entry.choices.first()?;
        Some(DecisionTaken::new(&entry.decision_id, &first.answer))
    }

    /// Segment lines of the whole block at `width` (was `_remount_rows`):
    /// header + one row per decision (its escalation reason as a dim WHY
    /// line beneath); a row that can't fit its chips inline wraps them onto
    /// their own indented lines (`-wrapped` treatment) so every chip stays
    /// visible and clickable.
    pub fn render_lines(&self, width: usize) -> Vec<Vec<Segment>> {
        self.lines_with_targets(width)
            .into_iter()
            .map(|(line, _)| line)
            .collect()
    }

    /// [`Self::render_lines`] plus what each line responds to when clicked
    /// — one function produces both so the hit map can never drift from
    /// the paint (the Textual side gets this for free from per-row widgets).
    pub fn lines_with_targets(&self, width: usize) -> Vec<(Vec<Segment>, LineTarget)> {
        let block = match &self.block {
            Some(block) if !block.items.is_empty() => block,
            _ => return Vec::new(),
        };
        let mut lines = vec![(header_segments(block.items.len()), LineTarget::None)];
        for (number, entry) in block.items.iter().enumerate().map(|(i, e)| (i + 1, e)) {
            let mut line = decision_text_segments(entry, number);
            if entry.multiple {
                // Multi-select: checkbox chips (✓/☐ by selection) + a finalize
                // chip. Presentational in the hit map -- toggling/submitting go
                // through the selection-state API (toggle_choice/submit_selection),
                // the donor's "pick then submit" flow, not a stray single answer.
                for (i, choice) in entry.choices.iter().enumerate() {
                    line.push(Segment::new("  "));
                    line.push(Segment {
                        style_token: StyleToken::Green,
                        bg_token: Some(StyleToken::BgTab),
                        ..Segment::new(multi_chip_text(choice, self.is_selected(&entry.decision_id, i)))
                    });
                }
                let count = self
                    .selected
                    .get(&entry.decision_id)
                    .map_or(0, |set| set.len());
                line.push(Segment::new("  "));
                line.push(Segment {
                    style_token: StyleToken::Orange,
                    bg_token: Some(StyleToken::BgTab),
                    ..Segment::new(submit_chip_text(count))
                });
                lines.push((line, LineTarget::None));
            } else if decision_row_wraps(entry, number, width) {
                lines.push((
                    line,
                    LineTarget::Row {
                        decision_id: entry.decision_id.clone(),
                        chips: Vec::new(),
                    },
                ));
                for (chip_index, choice) in entry.choices.iter().enumerate() {
                    lines.push((
                        vec![Segment::new("  "), chip_segment(choice)],
                        LineTarget::Chip {
                            decision_id: entry.decision_id.clone(),
                            chip_index,
                        },
                    ));
                }
            } else {
                let mut chips: Vec<(usize, usize, usize)> = Vec::new();
                let mut cursor: usize = line.iter().map(|segment| cell_len(&segment.text)).sum();
                for (chip_index, choice) in entry.choices.iter().enumerate() {
                    cursor += 2; // the "  " margin
                    let chip = chip_segment(choice);
                    let chip_width = cell_len(&chip.text);
                    chips.push((cursor, cursor + chip_width, chip_index));
                    cursor += chip_width;
                    line.push(Segment::new("  "));
                    line.push(chip);
                }
                lines.push((
                    line,
                    LineTarget::Row {
                        decision_id: entry.decision_id.clone(),
                        chips,
                    },
                ));
            }
            // Per-option help (donor renders opt.description under each option).
            for choice in &entry.choices {
                if !choice.description.is_empty() {
                    lines.push((
                        vec![Segment {
                            style_token: StyleToken::Dim,
                            ..Segment::new(option_description_line(choice))
                        }],
                        LineTarget::None,
                    ));
                }
            }
            if entry.custom {
                // Donor "Type your own answer" -> free-text affordance line.
                lines.push((
                    vec![Segment {
                        style_token: StyleToken::Dimmer,
                        ..Segment::new(custom_answer_line())
                    }],
                    LineTarget::None,
                ));
            }
            if !entry.reason.is_empty() {
                // The WHY is presentation only — not a click target (like
                // the header; Python mounts it as a plain Static).
                lines.push((
                    vec![Segment {
                        style_token: StyleToken::Dim,
                        ..Segment::new(decision_why_line(&entry.reason))
                    }],
                    LineTarget::None,
                ));
            }
        }
        lines
    }

    /// Map a click at `(row, col)` inside the rendered block to the
    /// decision it resolves: a chip span (or a wrapped chip line) acts with
    /// THAT chip's answer; anywhere else on a decision row acts on its
    /// first choice (Python `_DecisionRow.on_click`); the header and WHY
    /// lines are not click targets.
    pub fn hit(&self, width: usize, row: usize, col: usize) -> Option<DecisionTaken> {
        let targets = self.lines_with_targets(width);
        match &targets.get(row)?.1 {
            LineTarget::None => None,
            LineTarget::Chip {
                decision_id,
                chip_index,
            } => self.activate_chip(decision_id, *chip_index),
            LineTarget::Row { decision_id, chips } => {
                for (start, end, chip_index) in chips {
                    if col >= *start && col < *end {
                        return self.activate_chip(decision_id, *chip_index);
                    }
                }
                self.activate_row(decision_id)
            }
        }
    }

    fn entry(&self, decision_id: &str) -> Option<&NeedsYouEntry> {
        self.block
            .as_ref()?
            .items
            .iter()
            .find(|entry| entry.decision_id == decision_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mockup's deferred decision, verbatim (test_ui_lanes_needs_you.BLOCK).
    fn block() -> NeedsYouBlock {
        NeedsYouBlock::new(
            "b9",
            vec![NeedsYouEntry {
                choices: vec![NeedsYouChoice::new(
                    "yes · push to fork",
                    "push to fork mj/waypoint",
                )],
                ..NeedsYouEntry::new(
                    "decision-1",
                    "Push branch to origin was blocked (outside trust boundary). \
                     Push to fork mj/waypoint instead?",
                )
            }],
        )
    }

    fn plain(segments: &[Segment]) -> String {
        segments.iter().map(|s| s.text.as_str()).collect()
    }

    // -- pure helpers ---------------------------------------------------

    #[test]
    fn header_exact_strings() {
        assert_eq!(needs_you_header(1), "Needs you  1 deferred decision");
        assert_eq!(needs_you_header_line(2), "· Needs you  2 deferred decision");
    }

    #[test]
    fn chip_and_number_text() {
        assert_eq!(
            chip_text(&block().items[0].choices[0]),
            "[yes · push to fork]"
        );
        assert_eq!(decision_number_text(1), "  1 ");
    }

    #[test]
    fn applying_decision_line_exact() {
        assert_eq!(
            applying_decision_line("pushing to fork mj/waypoint"),
            "Applying decision: pushing to fork mj/waypoint"
        );
    }

    #[test]
    fn focused_lane_banner_exact_string() {
        assert_eq!(
            focused_lane_banner("researcher", "e07de0"),
            "focused: researcher · subagent of e07de0 · own context window \
             · results report back to parent · esc back"
        );
        let (prefix, tail) = focused_lane_banner_parts("coder", "e07de0");
        assert_eq!(prefix, "focused: coder ");
        assert_eq!(
            tail,
            "· subagent of e07de0 · own context window · results report back to parent · esc back"
        );
    }

    // -- widget behavior (state-level; Textual pilot mechanics skipped) --

    #[test]
    fn block_renders_header_and_numbered_rows() {
        let widget = NeedsYouList::new(Some(block()));
        assert_eq!(widget.header_text(), "· Needs you  1 deferred decision");
        let rows = widget.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, 1);
        let chips = &rows[0].1.choices;
        assert_eq!(chips.len(), 1);
        assert_eq!(chip_segment(&chips[0]).text, "[yes · push to fork]");
        // Rendered lines: orange header first, then the numbered row.
        let lines = widget.render_lines(160);
        assert_eq!(lines.len(), 2);
        assert_eq!(plain(&lines[0]), "· Needs you  1 deferred decision");
        assert_eq!(lines[0][0].style_token, StyleToken::Orange);
        assert!(plain(&lines[1]).starts_with("  1 "));
        assert_eq!(lines[1][0].style_token, StyleToken::Orange);
    }

    #[test]
    fn chip_click_posts_decision_taken() {
        let widget = NeedsYouList::new(Some(block()));
        assert_eq!(
            widget.activate_chip("decision-1", 0),
            Some(DecisionTaken::new("decision-1", "push to fork mj/waypoint"))
        );
        // Unknown chip / decision never fires.
        assert_eq!(widget.activate_chip("decision-1", 1), None);
        assert_eq!(widget.activate_chip("decision-999", 0), None);
    }

    #[test]
    fn row_click_acts_on_first_choice() {
        let widget = NeedsYouList::new(Some(block()));
        assert_eq!(
            widget.activate_row("decision-1"),
            Some(DecisionTaken::new("decision-1", "push to fork mj/waypoint"))
        );
    }

    #[test]
    fn row_wraps_at_narrow_width_so_chip_stays_visible() {
        // Spec §7/§12: chips are inline actionable click targets — the row
        // wraps (mockup: normal HTML flow) instead of clipping the chip off
        // the right edge at narrow terminal widths.
        let widget = NeedsYouList::new(Some(block()));
        let entry = &block().items[0];
        // Oracle (rich.cells.cell_len): 4 (number) + 93 (question) + 20 + 2 (chip).
        assert_eq!(decision_row_needed_width(entry, 1), 119);
        assert!(decision_row_wraps(entry, 1, 80));
        let lines = widget.render_lines(80);
        // header + question line + chip on its own line
        assert_eq!(lines.len(), 3);
        let chip_line = &lines[2];
        assert_eq!(plain(chip_line), "  [yes · push to fork]");
        // The chip stays whole → fully visible → clickable.
        assert_eq!(
            chip_line[1].text.chars().count(),
            "[yes · push to fork]".chars().count()
        );
        assert_eq!(chip_line[1].style_token, StyleToken::Green);
        assert_eq!(chip_line[1].bg_token, Some(StyleToken::BgTab));
        assert_eq!(
            widget.activate_chip("decision-1", 0),
            Some(DecisionTaken::new("decision-1", "push to fork mj/waypoint"))
        );
    }

    #[test]
    fn row_stays_single_line_when_it_fits() {
        let widget = NeedsYouList::new(Some(block()));
        let entry = &block().items[0];
        assert!(!decision_row_wraps(entry, 1, 160));
        // header + one combined text+chip line
        let lines = widget.render_lines(160);
        assert_eq!(lines.len(), 2);
        assert!(plain(&lines[1]).ends_with("  [yes · push to fork]"));
    }

    #[test]
    fn take_decision_programmatic_path() {
        let widget = NeedsYouList::new(Some(block()));
        assert_eq!(
            widget.take_decision("decision-1", "push to fork mj/waypoint"),
            DecisionTaken::new("decision-1", "push to fork mj/waypoint")
        );
    }

    #[test]
    fn update_block_rerenders() {
        let mut widget = NeedsYouList::new(Some(block()));
        let two = NeedsYouBlock::new(
            "b10",
            vec![
                block().items[0].clone(),
                NeedsYouEntry {
                    choices: vec![NeedsYouChoice::new("yes · retry", "retry with lockfile")],
                    ..NeedsYouEntry::new(
                        "decision-2",
                        "Install dependency left unresolved. Retry with lockfile?",
                    )
                },
            ],
        );
        widget.update_block(two);
        assert_eq!(widget.header_text(), "· Needs you  2 deferred decision");
        assert_eq!(
            widget.rows().iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            vec![1, 2]
        );
    }

    // -- segments beyond the Python widget tests (pin _DecisionText.render) --

    #[test]
    fn decision_text_highlight_and_reason_segments() {
        // Deferred-decision UX: the reason moved OFF the question row onto
        // its own dim WHY line (see needs_you_compact_rows_with_why_line).
        let entry = NeedsYouEntry {
            reason: "not authorized".into(),
            highlight: "mj/waypoint".into(),
            ..NeedsYouEntry::new("decision-1", "Push to fork mj/waypoint instead?")
        };
        let segments = decision_text_segments(&entry, 1);
        let rendered: Vec<(&str, StyleToken)> = segments
            .iter()
            .map(|s| (s.text.as_str(), s.style_token))
            .collect();
        assert_eq!(
            rendered,
            vec![
                ("  1 ", StyleToken::Orange),
                ("Push to fork ", StyleToken::Fg),
                ("mj/waypoint", StyleToken::Teal),
                (" instead?", StyleToken::Fg),
            ]
        );
        // Absent highlight: the whole question is one fg segment.
        let plain_entry = NeedsYouEntry::new("decision-2", "Allow x?");
        let segments = decision_text_segments(&plain_entry, 2);
        assert_eq!(segments[1].text, "Allow x?");
        assert_eq!(segments[1].style_token, StyleToken::Fg);
        assert_eq!(segments.len(), 2);
    }

    #[test]
    fn empty_or_missing_block_renders_nothing() {
        let widget = NeedsYouList::default();
        assert_eq!(widget.header_text(), "");
        assert!(widget.render_lines(80).is_empty());
        let empty = NeedsYouList::new(Some(NeedsYouBlock::new("b1", Vec::new())));
        assert!(empty.render_lines(80).is_empty());
    }

    // -- question-tool client UX (descriptions / multi-select / custom) -------

    /// A donor `question`-tool decision: multi-select + per-option
    /// descriptions + a free-text ("custom") affordance.
    fn question_block() -> NeedsYouBlock {
        NeedsYouBlock::new(
            "bq",
            vec![NeedsYouEntry {
                choices: vec![
                    NeedsYouChoice::new("Squash", "Squash")
                        .with_description("Combine into one commit"),
                    NeedsYouChoice::new("Rebase", "Rebase").with_description("Replay onto main"),
                ],
                multiple: true,
                custom: true,
                ..NeedsYouEntry::new("decision-q1", "Which merge strategy?")
            }],
        )
    }

    #[test]
    fn question_render_shows_descriptions_checkbox_selectall_and_custom() {
        let widget = NeedsYouList::new(Some(question_block()));
        let rendered: Vec<String> = widget
            .render_lines(200)
            .iter()
            .map(|line| plain(line))
            .collect();
        let joined = rendered.join("\n");
        assert!(joined.contains("(select all that apply)"), "no multi hint: {joined}");
        assert!(joined.contains("[☐ Squash]"), "no checkbox chip: {joined}");
        assert!(joined.contains("[☐ Rebase]"));
        assert!(joined.contains("[submit]"), "no submit chip: {joined}");
        assert!(rendered.iter().any(|l| l == "      Squash · Combine into one commit"));
        assert!(rendered.iter().any(|l| l == "      Rebase · Replay onto main"));
        assert!(rendered.iter().any(|l| l == "      + type your own answer"));
    }

    #[test]
    fn question_multi_chips_are_not_single_answer_targets() {
        // A multi-select chip must NOT answer on click with a single label --
        // the row is presentational; toggling/submit go through the state API.
        let widget = NeedsYouList::new(Some(question_block()));
        assert_eq!(widget.hit(200, 1, 40), None);
    }

    #[test]
    fn question_toggle_then_submit_is_comma_joined() {
        let mut widget = NeedsYouList::new(Some(question_block()));
        widget.toggle_choice("decision-q1", 0);
        widget.toggle_choice("decision-q1", 1);
        widget.toggle_choice("decision-q1", 0); // toggle off again
        assert_eq!(widget.selected_labels("decision-q1"), vec!["Rebase".to_string()]);
        widget.toggle_choice("decision-q1", 0);
        assert_eq!(
            widget.selected_labels("decision-q1"),
            vec!["Squash".to_string(), "Rebase".to_string()]
        );
        assert_eq!(
            widget.submit_selection("decision-q1"),
            Some(DecisionTaken::new("decision-q1", "Squash, Rebase"))
        );
        // The submit chip reflects the live pick count.
        let joined = widget
            .render_lines(200)
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("[submit 2]"), "count not reflected: {joined}");
    }

    #[test]
    fn question_submit_with_nothing_picked_is_none() {
        let widget = NeedsYouList::new(Some(question_block()));
        assert_eq!(widget.submit_selection("decision-q1"), None);
    }
}
