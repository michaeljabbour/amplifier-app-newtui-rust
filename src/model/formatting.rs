//! The one public home for token-count display formatting.
//!
//! Two DISTINCT display contracts live here, pinned by different tests for
//! different surfaces. They are deliberately NOT merged — each serves a
//! different part of the UI and renders the same count differently:
//!
//! - [`format_tokens_k`] — fixed one-decimal thousands (`0.0k` / `3.2k` /
//!   `1200.0k`). The turn-telemetry / lanes / demo-mockup surface: always
//!   `(tokens/1000).1f + "k"`, sub-1k counts included, never switches to
//!   `m` units.
//! - [`format_tokens_compact`] — compact human count (`742` / `4.1k` /
//!   `52k` / `1.2m`). The `/context` and `/doctor` surface: bare integer
//!   under 1k, adaptive-decimal `k`, `m` above a million.
//!
//! Pure arithmetic — no imports, no side effects — so it sits cleanly at
//! the bottom of the ADR-0007 layering and every layer above can share it.
//!
//! Port of `src/amplifier_app_newtui/model/formatting.py`.

/// Fixed one-decimal thousands: `0.0k` / `3.2k` / `1200.0k`.
///
/// The turn-telemetry surface (`TurnTelemetry` suffix/label, the
/// lanes-panel down-arrow `X.Xk tokens` figure, and the demo mockup's
/// rule labels). Always `(tokens/1000).toFixed(1) + "k"` per the
/// mockup — sub-1k counts are shown (`0.0k` at turn start) and it
/// never switches to `m` units, so 1.2M tokens reads `1200.0k`.
pub fn format_tokens_k(tokens: u64) -> String {
    format!("{:.1}k", tokens as f64 / 1_000.0)
}

/// Compact human count: `742` / `4.1k` / `52k` / `1.2m`.
///
/// The `/context` and `/doctor` surface. Bare integer below 1k;
/// `k` above that with a decimal only when it adds information
/// (`4.1k` but `8k`); `m` above a million.
pub fn format_tokens_compact(tokens: u64) -> String {
    if tokens < 1_000 {
        return tokens.to_string();
    }
    if tokens < 1_000_000 {
        let thousands = tokens as f64 / 1_000.0;
        if thousands < 10.0 {
            // Python: `round(thousands, 1) != round(thousands)` — i.e. the
            // one-decimal rounding carries a non-zero tenth. Both Python's
            // `round`/`:.1f` and Rust's `{:.1}` round the exact binary
            // double to nearest, ties to even, so the decimal strings agree.
            let one_decimal = format!("{thousands:.1}");
            if !one_decimal.ends_with(".0") {
                return format!("{one_decimal}k");
            }
        }
        // Python `round()` is banker's rounding (ties to even).
        return format!("{}k", thousands.round_ties_even() as u64);
    }
    format!("{:.1}m", tokens as f64 / 1_000_000.0)
}

/// Hard cap for [`command_digest`] output. Chosen so the full blocked line
/// (`  ⊘ blocked · <digest> · needs your ok — ctrl+y to review`) stays
/// inside the transcript's 100-cell reading measure.
pub const DIGEST_MAX_CHARS: usize = 48;

const QUOTES: &[char] = &['\'', '"'];

/// `text` unchanged when it fits, else hard-cut with a `…`.
///
/// Character-counted (not cells) to match Python `len` exactly.
fn truncate_chars(text: &str, width: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= width {
        text.to_string()
    } else {
        let mut cut: String = chars[..width.saturating_sub(1)].iter().collect();
        cut.push('…');
        cut
    }
}

/// The path a `>` / `>>` redirection writes, or `""`.
///
/// Whitespace-token based on purpose (matches the reducer's shell-command
/// handling): both the spaced form (`> path`) and the attached form
/// (`>path` / `>>path`) are recognized; `2>` etc. are not writes we can
/// name a target for and fall through.
fn redirect_target(tokens: &[&str]) -> String {
    for (index, token) in tokens.iter().enumerate() {
        if *token == ">" || *token == ">>" {
            if let Some(next) = tokens.get(index + 1) {
                return next.trim_matches(QUOTES).to_string();
            }
        } else if let Some(rest) = token.strip_prefix(">>") {
            if !rest.is_empty() {
                return rest.trim_matches(QUOTES).to_string();
            }
        } else if let Some(rest) = token.strip_prefix('>') {
            if !rest.is_empty() && !rest.starts_with('>') {
                return rest.trim_matches(QUOTES).to_string();
            }
        }
    }
    String::new()
}

/// Verb-noun digest of a (possibly multi-line) shell command — the port of
/// Python `command_digest` (deferred-decision UX). Deterministic and
/// dependency-free so the Python and Rust apps render byte-identical
/// digests:
///
/// - heredoc (`<<TAG` on the first line): `write <redirect target>
///   (heredoc, N lines)` — N is the body line count between the marker
///   line and the closing tag; without a redirect target the command's
///   first word stands in for `write <target>`.
/// - other multi-line commands: first line + ` (+N lines)`.
/// - single line with a `>` / `>>` redirect: `write <target>`.
/// - anything else: the whitespace-collapsed first line.
///
/// Every shape is hard-truncated at `width` characters.
pub fn command_digest(command: &str, width: usize) -> String {
    let lines: Vec<&str> = command
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    if lines.is_empty() {
        return "(command)".to_string();
    }
    let first = lines[0].split_whitespace().collect::<Vec<_>>().join(" ");
    let tokens: Vec<&str> = first.split_whitespace().collect();
    if first.contains("<<") {
        let target = redirect_target(&tokens);
        let head = if target.is_empty() {
            tokens.first().copied().unwrap_or("(command)").to_string()
        } else {
            format!("write {target}")
        };
        if lines.len() > 1 {
            let body_lines = lines.len().saturating_sub(2);
            let plural = if body_lines == 1 { "" } else { "s" };
            return truncate_chars(
                &format!("{head} (heredoc, {body_lines} line{plural})"),
                width,
            );
        }
        // Whitespace-collapsed heredoc (queue-sanitized actions lose their
        // newlines): the body length is unknowable — say so honestly.
        return truncate_chars(&format!("{head} (heredoc)"), width);
    }
    if lines.len() > 1 {
        let suffix = format!(" (+{} lines)", lines.len() - 1);
        let head = truncate_chars(&first, width.saturating_sub(suffix.chars().count()).max(1));
        return truncate_chars(&format!("{head}{suffix}"), width);
    }
    let target = redirect_target(&tokens);
    if !target.is_empty() {
        return truncate_chars(&format!("write {target}"), width);
    }
    truncate_chars(&first, width)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pins `test_format_tokens_k_is_fixed_one_decimal_thousands`.
    #[test]
    fn test_format_tokens_k_is_fixed_one_decimal_thousands() {
        // Sub-1k is shown, never rounded away; never switches to m-units.
        assert_eq!(format_tokens_k(0), "0.0k");
        assert_eq!(format_tokens_k(608), "0.6k");
        assert_eq!(format_tokens_k(3_200), "3.2k");
        assert_eq!(format_tokens_k(52_000), "52.0k");
        assert_eq!(format_tokens_k(1_200_000), "1200.0k");
    }

    /// Pins `test_format_tokens_compact_is_adaptive_human_units`.
    #[test]
    fn test_format_tokens_compact_is_adaptive_human_units() {
        assert_eq!(format_tokens_compact(742), "742");
        assert_eq!(format_tokens_compact(4_100), "4.1k");
        assert_eq!(format_tokens_compact(8_000), "8k");
        assert_eq!(format_tokens_compact(52_000), "52k");
        assert_eq!(format_tokens_compact(118_000), "118k");
        assert_eq!(format_tokens_compact(200_000), "200k");
        assert_eq!(format_tokens_compact(1_200_000), "1.2m");
    }

    /// Not from the Python test file: edge values oracle-checked against the
    /// real Python implementation (`uv run python`) to pin rounding parity.
    #[test]
    fn test_oracle_checked_rounding_edges_match_python() {
        assert_eq!(format_tokens_k(9_999), "10.0k");
        assert_eq!(format_tokens_k(999_500), "999.5k");
        assert_eq!(format_tokens_compact(950), "950");
        assert_eq!(format_tokens_compact(1_050), "1.1k"); // double 1.05 rounds up
        assert_eq!(format_tokens_compact(9_500), "9.5k");
        assert_eq!(format_tokens_compact(9_950), "9.9k"); // double 9.95 rounds down
        assert_eq!(format_tokens_compact(9_999), "10k");
        assert_eq!(format_tokens_compact(999_499), "999k");
        assert_eq!(format_tokens_compact(999_500), "1000k"); // banker's: ties to even
        assert_eq!(format_tokens_compact(1_000_000), "1.0m");
        assert_eq!(format_tokens_compact(1_049_999), "1.0m");
    }

    /// Pins Python tests/test_decision_flow_ux.py::test_command_digest_shapes
    /// — the shared verb-noun summarization must be byte-identical across
    /// the two apps (deferred-decision UX).
    #[test]
    fn test_command_digest_shapes() {
        let heredoc = {
            let body: Vec<String> = (1..=14).map(|n| format!("print({n})")).collect();
            format!("cat > /tmp/diag/build2.py <<'PY'\n{}\nPY", body.join("\n"))
        };
        // The task's canonical example, verbatim.
        assert_eq!(
            command_digest(&heredoc, DIGEST_MAX_CHARS),
            "write /tmp/diag/build2.py (heredoc, 14 lines)"
        );
        // Heredoc without a redirect target: the head word stands in.
        assert_eq!(
            command_digest("python3 <<'EOF'\nx\nEOF", DIGEST_MAX_CHARS),
            "python3 (heredoc, 1 line)"
        );
        // Whitespace-collapsed heredoc (queue-sanitized actions lose their
        // newlines): the body length is unknowable — say so honestly.
        assert_eq!(
            command_digest("cat > /tmp/x.py <<'PY' print(1) PY", DIGEST_MAX_CHARS),
            "write /tmp/x.py (heredoc)"
        );
        // Plain multi-line: first line + a (+N lines) tail.
        assert_eq!(
            command_digest("echo one\necho two\necho three", DIGEST_MAX_CHARS),
            "echo one (+2 lines)"
        );
        // Single-line redirect is a write of its target.
        assert_eq!(
            command_digest("echo hi > /etc/motd", DIGEST_MAX_CHARS),
            "write /etc/motd"
        );
        assert_eq!(
            command_digest("echo hi >>/var/log/x.log", DIGEST_MAX_CHARS),
            "write /var/log/x.log"
        );
        // Short commands pass through unchanged (existing ⊘ pins hold).
        assert_eq!(
            command_digest("git push --force origin main", DIGEST_MAX_CHARS),
            "git push --force origin main"
        );
        assert_eq!(
            command_digest("uv run pytest", DIGEST_MAX_CHARS),
            "uv run pytest"
        );
        // Hard cap at the digest measure.
        let long = "x".repeat(200);
        let digest = command_digest(&long, DIGEST_MAX_CHARS);
        assert_eq!(digest.chars().count(), DIGEST_MAX_CHARS);
        assert!(digest.ends_with('…'));
        assert_eq!(command_digest("", DIGEST_MAX_CHARS), "(command)");
    }

    /// Pins `test_surfaces_diverge_on_the_same_count`.
    #[test]
    fn test_surfaces_diverge_on_the_same_count() {
        // Same input, two contracts: this difference is intentional, not a bug.
        assert_eq!(format_tokens_k(52_000), "52.0k");
        assert_eq!(format_tokens_compact(52_000), "52k");
        assert_ne!(format_tokens_k(52_000), format_tokens_compact(52_000));
    }
}
