//! Pure `/tag` command dispatch + wire-response notice formatting.
//!
//! Port of the tag-verb handling in `ui/app.py::manage_tags` (verb → op)
//! and the `_tag_message` / `_show_tags` notice text in
//! `ui/app.py` + `kernel/runtime.py`. Kept pure and widget-free so it
//! unit-tests as plain values; the app glues it to the adapter (op out)
//! and to `handle_wire` (response → notice/block).

/// One `/tag` sub-verb resolved from the command args.
///
/// The op variants each map to a serve `tag.*` op; [`TagAction::Notice`]
/// carries a usage/help line to surface without touching the wire (Python's
/// `show_notice("usage: …")` branches).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagAction {
    /// `/tag` | `/tag list` — the live session's tags (`tag.list`).
    List,
    /// `/tag add <t..>` — attach tags (`tag.add`).
    Add(Vec<String>),
    /// `/tag rm <t..>` — detach tags (`tag.remove`).
    Remove(Vec<String>),
    /// `/tag sessions <tag>` — stored sessions carrying <tag> (`tag.sessions`).
    Sessions(String),
    /// A usage/help line to surface as a notice (no op fired).
    Notice(String),
}

/// Resolve `/tag` args to an action — the exact verb grammar of Python's
/// `manage_tags` dispatch (`list`/`ls`/`show`, `add`, `rm`/`remove`/`del`/
/// `delete`, `sessions`), defaulting to `list` and falling back to a usage
/// line for anything unrecognized.
pub fn parse_tag_command(args: &str) -> TagAction {
    let parts: Vec<&str> = args.split_whitespace().collect();
    let verb = parts.first().map(|v| v.to_lowercase()).unwrap_or_else(|| "list".to_string());
    let rest: Vec<String> = parts.iter().skip(1).map(|s| s.to_string()).collect();
    match verb.as_str() {
        "list" | "ls" | "show" if rest.is_empty() => TagAction::List,
        "add" if rest.is_empty() => {
            TagAction::Notice("usage: /tag add <name> [name ...]".to_string())
        }
        "add" => TagAction::Add(rest),
        "rm" | "remove" | "del" | "delete" if rest.is_empty() => {
            TagAction::Notice("usage: /tag rm <name> [name ...]".to_string())
        }
        "rm" | "remove" | "del" | "delete" => TagAction::Remove(rest),
        "sessions" => match rest.into_iter().next() {
            Some(tag) => TagAction::Sessions(tag),
            None => TagAction::Notice("usage: /tag sessions <tag>".to_string()),
        },
        _ => TagAction::Notice(
            "usage: /tag [list | add <name> | rm <name> | sessions <tag>]".to_string(),
        ),
    }
}

/// The `/tag list` notice (Python `app._show_tags`): the live tags joined,
/// or the empty-state hint.
pub fn tag_list_notice(tags: &[String]) -> String {
    if tags.is_empty() {
        "no session tags \u{b7} attach with /tag add <name>".to_string()
    } else {
        format!("tags: {}", tags.join(", "))
    }
}

/// The `tag.updated` notice (port of `kernel.runtime._tag_message`): the
/// add/remove outcome as the one-liner the transcript shows. `op` is the
/// wire op name (`"tag.add"` / `"tag.remove"`).
pub fn tag_updated_notice(
    op: &str,
    ok: bool,
    tags: &[String],
    changed: &[String],
    rejected: &[String],
    error: Option<&str>,
) -> String {
    if !ok {
        return error.filter(|e| !e.is_empty()).unwrap_or("could not update tags").to_string();
    }
    let now = if tags.is_empty() { "(none)".to_string() } else { tags.join(", ") };
    let mut line = if !changed.is_empty() {
        let head = if op == "tag.add" { "tagged" } else { "untagged" };
        format!("{head} \u{b7} {} \u{b7} now: {now}", changed.join(", "))
    } else if op == "tag.add" {
        format!("no new tags \u{b7} now: {now}")
    } else {
        format!("no matching tags \u{b7} now: {now}")
    };
    if !rejected.is_empty() {
        line.push_str(&format!(" \u{b7} rejected: {}", rejected.join(", ")));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    // Mirrors tests/test_commands_tag.py's verb table + app.py::manage_tags.
    #[test]
    fn parse_tag_command_matches_python_dispatch() {
        assert_eq!(parse_tag_command(""), TagAction::List);
        assert_eq!(parse_tag_command("list"), TagAction::List);
        assert_eq!(parse_tag_command("ls"), TagAction::List);
        assert_eq!(parse_tag_command("show"), TagAction::List);
        assert_eq!(parse_tag_command("add frontend urgent"), TagAction::Add(v(&["frontend", "urgent"])));
        assert_eq!(parse_tag_command("rm urgent"), TagAction::Remove(v(&["urgent"])));
        assert_eq!(parse_tag_command("remove urgent"), TagAction::Remove(v(&["urgent"])));
        assert_eq!(parse_tag_command("sessions frontend"), TagAction::Sessions("frontend".to_string()));
    }

    #[test]
    fn parse_tag_command_usage_lines() {
        assert!(matches!(parse_tag_command("add"), TagAction::Notice(n) if n.contains("usage: /tag add")));
        assert!(matches!(parse_tag_command("rm"), TagAction::Notice(n) if n.contains("usage: /tag rm")));
        assert!(matches!(parse_tag_command("sessions"), TagAction::Notice(n) if n.contains("usage: /tag sessions")));
        // A bare unknown verb (and `list` with junk) fall through to the summary usage.
        assert!(matches!(parse_tag_command("wat"), TagAction::Notice(n) if n.contains("/tag [list")));
        assert!(matches!(parse_tag_command("list extra"), TagAction::Notice(n) if n.contains("/tag [list")));
    }

    #[test]
    fn tag_list_notice_states() {
        assert_eq!(tag_list_notice(&[]), "no session tags \u{b7} attach with /tag add <name>");
        assert_eq!(tag_list_notice(&v(&["a", "b"])), "tags: a, b");
    }

    // Port of kernel.runtime._tag_message happy/edge paths.
    #[test]
    fn tag_updated_notice_matches_tag_message() {
        assert_eq!(
            tag_updated_notice("tag.add", true, &v(&["frontend", "urgent"]), &v(&["urgent"]), &[], None),
            "tagged \u{b7} urgent \u{b7} now: frontend, urgent"
        );
        assert_eq!(
            tag_updated_notice("tag.remove", true, &v(&["frontend"]), &v(&["urgent"]), &[], None),
            "untagged \u{b7} urgent \u{b7} now: frontend"
        );
        assert_eq!(
            tag_updated_notice("tag.add", true, &v(&["frontend"]), &[], &[], None),
            "no new tags \u{b7} now: frontend"
        );
        assert_eq!(
            tag_updated_notice("tag.remove", true, &[], &[], &[], None),
            "no matching tags \u{b7} now: (none)"
        );
        assert_eq!(
            tag_updated_notice("tag.add", true, &v(&["ok"]), &v(&["ok"]), &v(&["BAD!"]), None),
            "tagged \u{b7} ok \u{b7} now: ok \u{b7} rejected: BAD!"
        );
        assert_eq!(
            tag_updated_notice("tag.add", false, &[], &[], &[], Some("too many tags")),
            "too many tags"
        );
    }
}
