//! External-editor compose: open `$VISUAL`/`$EDITOR` on a temp markdown file
//! seeded with the composer draft, then read it back (normalized).
//!
//! Behavioral port of opencode `packages/tui/src/editor.ts` (`openEditor` /
//! `normalizePromptContent`) — NO opencode source is imported, vendored, or
//! copied; this is a from-scratch reimplementation of the observed contract
//! (see `.ai/oc_donor.md` in the Python worktree).
//!
//! Client-local pure logic: the temp-file dance + local `$EDITOR` subprocess.
//! There is ZERO protocol / serve / backend involvement — this is the Rust
//! CLIENT's own kernel layer, not the amplifier-core kernel. The editor
//! invocation is injected as a `runner` closure so the seeding / read-back /
//! normalization / cleanup stays unit-testable with no real editor and no
//! terminal; `main.rs` supplies a runner that tears down and rebuilds the
//! alternate screen + raw mode around a real subprocess (the ratatui
//! analogue of Python Textual's `App.suspend`).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// How the editor process ended (the donor distinguishes exit code from
/// signal in its error message; `main.rs` maps `ExitStatus` onto this).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorExit {
    /// The editor exited with this status code (`0` == success).
    Code(i32),
    /// The editor was terminated by a signal (no exit code).
    Signal,
}

/// The editor-invocation seam: run `argv` in `cwd` (the process cwd when
/// `None`), returning how the editor exited or an `io::Error` if the binary
/// could not be spawned. `main.rs` supplies a runner that suspends the TUI
/// around a real subprocess; tests inject a fake.
pub type EditorRunner<'a> = dyn FnMut(&[String], Option<&str>) -> io::Result<EditorExit> + 'a;

/// The result of a compose attempt (a tagged union over the outcome).
///
/// On every variant the caller restores the TUI cleanly; the draft is only
/// replaced on [`EditorOutcome::Ok`], and every other variant leaves it
/// untouched with a reason to surface as a notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorOutcome {
    /// Editor exited 0 and the file was non-empty; the normalized content.
    Ok(String),
    /// Neither `$VISUAL` nor `$EDITOR` is set (donor: no hardcoded fallback).
    NoEditor,
    /// The file was empty after editing (donor: an empty read-back is "no content").
    Empty,
    /// The editor exited non-zero / by signal; a human-readable detail.
    ExitError(String),
    /// The editor binary could not be spawned; a human-readable detail.
    SpawnError(String),
}

/// `$VISUAL` then `$EDITOR`; `None` if neither is set.
///
/// Matches the donor exactly — there is NO hardcoded `vi`/`nano` fallback;
/// the caller turns `None` into a user-facing notice rather than a silent
/// no-op. Whitespace-only values are skipped.
pub fn resolve_editor(environ: &HashMap<String, String>) -> Option<String> {
    for name in ["VISUAL", "EDITOR"] {
        if let Some(value) = environ.get(name) {
            if !value.trim().is_empty() {
                return Some(value.clone());
            }
        }
    }
    None
}

/// The current process environment as a map (the `main.rs` entry point).
pub fn current_environ() -> HashMap<String, String> {
    std::env::vars().collect()
}

/// Strip exactly one trailing newline (CRLF or LF) IFF the remaining body is
/// a single line; multi-line content keeps its trailing newline.
///
/// Byte-for-byte port of the donor `normalizePromptContent` (see
/// `.ai/oc_donor.md` for the vector table). Rust `fs::read_to_string` does no
/// newline translation, so a real CRLF reaches here intact.
pub fn normalize_prompt_content(content: &str) -> String {
    if let Some(body) = content.strip_suffix("\r\n") {
        if !body.contains('\n') && !body.contains('\r') {
            return body.to_string();
        }
        return content.to_string();
    }
    if let Some(body) = content.strip_suffix('\n') {
        if !body.contains('\n') && !body.contains('\r') {
            return body.to_string();
        }
        return content.to_string();
    }
    content.to_string()
}

/// Seed a temp `.md` file with `draft`, run the editor via `runner`, and read
/// the file back normalized.
///
/// Pure orchestration: no terminal, no ratatui. The temp file is ALWAYS
/// removed (donor `finally`). See `.ai/oc_donor.md` for the contract and the
/// deliberate `env::temp_dir()`-based naming deviation from the donor's
/// `Date.now()` basename (a per-process counter + pid + nanos + `create_new`,
/// so the name is unique without the timestamp-collision race).
pub fn compose_in_editor(
    draft: &str,
    environ: &HashMap<String, String>,
    cwd: Option<&str>,
    runner: &mut EditorRunner<'_>,
) -> EditorOutcome {
    let Some(editor) = resolve_editor(environ) else {
        return EditorOutcome::NoEditor;
    };
    let run_cwd = cwd.filter(|dir| Path::new(dir).is_dir());
    let path = match create_temp_md() {
        Ok(path) => path,
        Err(error) => return EditorOutcome::SpawnError(format!("temp file: {error}")),
    };
    let outcome = compose_with_path(draft, &editor, run_cwd, runner, &path);
    let _ = fs::remove_file(&path); // donor finally: always clean up
    outcome
}

fn compose_with_path(
    draft: &str,
    editor: &str,
    run_cwd: Option<&str>,
    runner: &mut EditorRunner<'_>,
    path: &Path,
) -> EditorOutcome {
    // Seed byte-for-byte (fs::write does no newline translation).
    if let Err(error) = fs::write(path, draft) {
        return EditorOutcome::SpawnError(format!("seed temp file: {error}"));
    }
    let argv = build_argv(editor, path);
    match runner(&argv, run_cwd) {
        Err(error) => EditorOutcome::SpawnError(error.to_string()),
        Ok(EditorExit::Signal) => {
            EditorOutcome::ExitError("editor terminated by signal".to_string())
        }
        Ok(EditorExit::Code(code)) if code != 0 => {
            EditorOutcome::ExitError(format!("editor exited with code {code}"))
        }
        Ok(EditorExit::Code(_)) => match fs::read_to_string(path) {
            Err(error) => EditorOutcome::SpawnError(format!("read back: {error}")),
            Ok(content) if content.is_empty() => EditorOutcome::Empty,
            Ok(content) => EditorOutcome::Ok(normalize_prompt_content(&content)),
        },
    }
}

/// `editor.split_whitespace()` + the temp path as the last arg (donor
/// `editor.split(" ")` + file). Whitespace-splitting drops empty tokens a
/// naive single-space split would leave for `"code  -w"`.
fn build_argv(editor: &str, path: &Path) -> Vec<String> {
    let mut argv: Vec<String> = editor.split_whitespace().map(String::from).collect();
    argv.push(path.to_string_lossy().into_owned());
    argv
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn create_temp_md() -> io::Result<PathBuf> {
    for _ in 0..8 {
        let path = temp_candidate();
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a unique temp file",
    ))
}

fn temp_candidate() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("amplifier-compose-{pid}-{nanos}-{seq}.md"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn env_with(editor: Option<&str>, visual: Option<&str>) -> HashMap<String, String> {
        let mut map = HashMap::new();
        if let Some(value) = editor {
            map.insert("EDITOR".to_string(), value.to_string());
        }
        if let Some(value) = visual {
            map.insert("VISUAL".to_string(), value.to_string());
        }
        map
    }

    #[test]
    fn test_normalize_matches_donor_vectors() {
        // (input, expected) — the same table pinned on the Python side.
        let cases = [
            ("hello\n", "hello"),
            ("hello\r\n", "hello"),
            ("hello", "hello"),
            ("a\nb\n", "a\nb\n"),
            ("a\nb", "a\nb"),
            ("hello\n\n", "hello\n\n"),
            ("\n", ""),
            ("", ""),
            ("hi\r", "hi\r"),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_prompt_content(input), expected, "input={input:?}");
        }
    }

    #[test]
    fn test_resolve_editor_prefers_visual_then_editor_then_none() {
        assert_eq!(
            resolve_editor(&env_with(Some("ed"), Some("vis"))).as_deref(),
            Some("vis")
        );
        assert_eq!(
            resolve_editor(&env_with(Some("ed"), None)).as_deref(),
            Some("ed")
        );
        assert_eq!(resolve_editor(&env_with(None, None)), None);
        // whitespace-only VISUAL is skipped
        assert_eq!(
            resolve_editor(&env_with(Some("ed"), Some("   "))).as_deref(),
            Some("ed")
        );
    }

    #[test]
    fn test_compose_ok_seeds_draft_and_reads_back_normalized() {
        let mut seen_seed = String::new();
        let mut seen_argv: Vec<String> = Vec::new();
        let mut seen_path = String::new();
        let outcome = {
            let mut runner = |argv: &[String], _cwd: Option<&str>| -> io::Result<EditorExit> {
                let path = argv.last().unwrap().clone();
                seen_argv = argv.to_vec();
                seen_path = path.clone();
                seen_seed = fs::read_to_string(&path)?;
                let mut file = fs::OpenOptions::new().append(true).open(&path)?;
                writeln!(file, "MARK")?; // editor appends a marker + trailing newline
                Ok(EditorExit::Code(0))
            };
            compose_in_editor("hello", &env_with(Some("fake-editor"), None), None, &mut runner)
        };
        assert_eq!(outcome, EditorOutcome::Ok("helloMARK".to_string()));
        assert_eq!(seen_seed, "hello"); // seeded verbatim
        assert!(seen_path.ends_with(".md")); // markdown temp file
        assert_eq!(seen_argv, vec!["fake-editor".to_string(), seen_path.clone()]);
        assert!(!Path::new(&seen_path).exists()); // cleaned up
    }

    #[test]
    fn test_compose_splits_editor_command_into_argv() {
        let mut seen_argv: Vec<String> = Vec::new();
        let _ = {
            let mut runner = |argv: &[String], _cwd: Option<&str>| -> io::Result<EditorExit> {
                seen_argv = argv.to_vec();
                let mut file = fs::OpenOptions::new().append(true).open(argv.last().unwrap())?;
                write!(file, "x")?;
                Ok(EditorExit::Code(0))
            };
            compose_in_editor("d", &env_with(Some("code -w --foo"), None), None, &mut runner)
        };
        assert_eq!(&seen_argv[..3], ["code", "-w", "--foo"]);
        assert!(seen_argv.last().unwrap().ends_with(".md"));
    }

    #[test]
    fn test_compose_multiline_keeps_trailing_newline() {
        let mut runner = |argv: &[String], _cwd: Option<&str>| -> io::Result<EditorExit> {
            fs::write(argv.last().unwrap(), "one\ntwo\n")?;
            Ok(EditorExit::Code(0))
        };
        let outcome =
            compose_in_editor("seed", &env_with(Some("e"), None), None, &mut runner);
        assert_eq!(outcome, EditorOutcome::Ok("one\ntwo\n".to_string()));
    }

    #[test]
    fn test_compose_crlf_single_line_is_stripped_on_readback() {
        let mut runner = |argv: &[String], _cwd: Option<&str>| -> io::Result<EditorExit> {
            fs::write(argv.last().unwrap(), "windows\r\n")?; // a real CRLF survives
            Ok(EditorExit::Code(0))
        };
        let outcome =
            compose_in_editor("seed", &env_with(Some("e"), None), None, &mut runner);
        assert_eq!(outcome, EditorOutcome::Ok("windows".to_string()));
    }

    #[test]
    fn test_compose_empty_file_is_empty_outcome() {
        let mut runner = |argv: &[String], _cwd: Option<&str>| -> io::Result<EditorExit> {
            fs::write(argv.last().unwrap(), "")?; // truncate to empty
            Ok(EditorExit::Code(0))
        };
        assert_eq!(
            compose_in_editor("hello", &env_with(Some("e"), None), None, &mut runner),
            EditorOutcome::Empty
        );
    }

    #[test]
    fn test_compose_nonzero_exit_is_exit_error() {
        let mut runner = |_argv: &[String], _cwd: Option<&str>| Ok(EditorExit::Code(3));
        let outcome =
            compose_in_editor("x", &env_with(Some("e"), None), None, &mut runner);
        assert_eq!(
            outcome,
            EditorOutcome::ExitError("editor exited with code 3".to_string())
        );
    }

    #[test]
    fn test_compose_signal_is_exit_error() {
        let mut runner = |_argv: &[String], _cwd: Option<&str>| Ok(EditorExit::Signal);
        let outcome =
            compose_in_editor("x", &env_with(Some("e"), None), None, &mut runner);
        assert!(matches!(outcome, EditorOutcome::ExitError(_)));
    }

    #[test]
    fn test_compose_spawn_failure_is_spawn_error() {
        let mut runner = |_argv: &[String], _cwd: Option<&str>| {
            Err(io::Error::new(io::ErrorKind::NotFound, "no such editor"))
        };
        let outcome =
            compose_in_editor("x", &env_with(Some("e"), None), None, &mut runner);
        match outcome {
            EditorOutcome::SpawnError(detail) => assert!(detail.contains("no such editor")),
            other => panic!("expected SpawnError, got {other:?}"),
        }
    }

    #[test]
    fn test_compose_no_editor_never_runs_the_runner() {
        let mut runner = |_argv: &[String], _cwd: Option<&str>| -> io::Result<EditorExit> {
            panic!("runner must not run without an editor");
        };
        assert_eq!(
            compose_in_editor("x", &env_with(None, None), None, &mut runner),
            EditorOutcome::NoEditor
        );
    }

    #[test]
    fn test_compose_validates_cwd_and_falls_back_when_missing() {
        let dir = std::env::temp_dir();
        let dir_str = dir.to_string_lossy().into_owned();
        let mut seen: Vec<Option<String>> = Vec::new();
        let _ = {
            let mut runner = |argv: &[String], cwd: Option<&str>| -> io::Result<EditorExit> {
                seen.push(cwd.map(str::to_string));
                let mut file = fs::OpenOptions::new().append(true).open(argv.last().unwrap())?;
                write!(file, "x")?;
                Ok(EditorExit::Code(0))
            };
            compose_in_editor("d", &env_with(Some("e"), None), Some(&dir_str), &mut runner);
            compose_in_editor("d", &env_with(Some("e"), None), Some("/no/such/dir/xyz-42"), &mut runner)
        };
        assert_eq!(seen, vec![Some(dir_str), None]);
    }

    #[test]
    fn test_compose_removes_temp_file_even_on_error() {
        let mut captured = String::new();
        let _ = {
            let mut runner = |argv: &[String], _cwd: Option<&str>| -> io::Result<EditorExit> {
                captured = argv.last().unwrap().clone();
                Ok(EditorExit::Code(7)) // non-zero -> exit_error, but still cleaned up
            };
            compose_in_editor("x", &env_with(Some("e"), None), None, &mut runner)
        };
        assert!(!captured.is_empty() && !Path::new(&captured).exists());
    }
}
