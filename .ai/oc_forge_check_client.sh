#!/usr/bin/env bash
# .ai/oc_forge_check_client.sh — HGT forge probe for capability
# prompt-frecency-history-client.
#
# Authored BEFORE implementation (red -> green): defines the acceptance test for
# the frecency-ranked prompt-recall autosuggestion surface in BOTH clients.
#
#   Client A (Python/Textual): boot the REAL demo TUI (`uv run amplifier-newtui
#     --demo`) from Host A. --demo auto-plays an intro turn, so readiness gates on
#     PROOF-OF-EFFECT (the composer placeholder painted) AND the idle footer hint
#     (`ctrl-r rewind`); submissions are retried from idle. Seed the in-session
#     ring by submitting 3 prompts (two "de…" prompts, the frequent one twice),
#     then type the prefix "de" WITHOUT submitting and assert the recall ghost
#     renders the frecency-best completion on the CURRENT screen — pinned to the
#     strip by the "history recall:" label so a transcript echo can't spoof it.
#   Client B (Rust/ratatui): cargo build; boot the REAL binary against
#     `uv run --project <A> amplifier-newtui serve` (the serve carrying
#     history.query). serve needs provider creds + a cold tool install, so it is
#     polled generously and SKIPPED (not failed) if it never reaches readiness —
#     the wire contract + strip render are golden-tested deterministically. When
#     it does boot we pre-seed THIS project's repl_history (backed up + restored),
#     type "de", and assert serve's ranked history.list paints the same ghost.
#
# Assertions poll the CURRENT SCREEN (forge screen | grep) — more robust than
# forge wait, which races the redraw tick.
set -u

FORGE="${FORGE:-/Users/michaeljabbour/.claude/skills/amplifier-skill-forge/tools/forge.py}"
A="/Users/michaeljabbour/dev/newtui-wt/prompt-frecency-history-client"        # Host A (Python)
B="/Users/michaeljabbour/dev/newtui-rust-wt/prompt-frecency-history-client"   # Host B (Rust)
TAG="frecency-client"
CR="$(printf '\r')"     # carriage return = the Enter key (submit); a bare
                     # newline is delivered as ctrl+j (insert newline), NOT submit.

pass=0; fail=0
ok(){ echo "PASS: $*"; pass=$((pass+1)); }
no(){ echo "FAIL: $*"; fail=$((fail+1)); }
forge(){ python "$FORGE" "$@"; }
cleanup(){ forge close-tag "$TAG" >/dev/null 2>&1 || true; }
trap cleanup EXIT

# poll SID PATTERN [TIMEOUT] — grep the current screen once a second until match.
poll(){
  local sid="$1" pat="$2" t="${3:-30}" i=0
  while [ "$i" -lt "$t" ]; do
    if forge screen "$sid" | grep -qF "$pat"; then return 0; fi
    sleep 1; i=$((i+1))
  done
  return 1
}
# wait_idle SID — the footer's idle hint proves the intro/seed turn finished.
wait_idle(){ poll "$1" "ctrl-r rewind" "${2:-90}"; }

# submit_from_idle SID TEXT — retry a submission until it lands from idle.
submit_from_idle(){
  local sid="$1" text="$2" tries=0
  while [ "$tries" -lt 5 ]; do
    if wait_idle "$sid" 90; then
      forge type "$sid" "$text" --no-newline
      forge type "$sid" "$CR" --no-newline   # Enter => submit (see CR note above)
      sleep 1
      return 0
    fi
    tries=$((tries+1))
  done
  return 1
}

echo "== forge doctor =="
forge doctor || { echo "forge unhealthy"; exit 2; }

# ---------------------------------------------------------------------------
# Client A — Python/Textual demo (offline; no credentials needed)
# ---------------------------------------------------------------------------
echo "== Client A: Python demo TUI =="
SID_PY="$(forge new --program uv --arg run --arg amplifier-newtui --arg=--demo \
    --cwd "$A" --tag "$TAG" --cols 120 --rows 40)"
echo "python sid=$SID_PY"
if poll "$SID_PY" "Message Amplifier" 90; then
  # Baseline: the recall ghost is absent on an empty composer.
  if forge screen "$SID_PY" | grep -qF "history recall:"; then
    no "Python baseline should NOT show a recall ghost on an empty composer"
  else
    ok "Python baseline composer has no recall ghost"
  fi

  # Seed the in-session ring: deploy (x2, non-consecutive) beats delete (x1).
  seeded=1
  submit_from_idle "$SID_PY" "deploy the release" || seeded=0
  submit_from_idle "$SID_PY" "delete the cache"   || seeded=0
  submit_from_idle "$SID_PY" "deploy the release" || seeded=0

  if [ "$seeded" -eq 1 ] && wait_idle "$SID_PY" 90; then
    # Type the prefix WITHOUT submitting (non-chord trigger, appears while typing).
    forge type "$SID_PY" "de" --no-newline
    if poll "$SID_PY" "history recall:" 15; then
      ok "Python recall ghost appears while typing the prefix 'de'"
    else
      no "Python recall ghost never appeared for prefix 'de'"; forge screen "$SID_PY" | tail -8
    fi
    # Frecency ranking: the frequent 'deploy…' outranks the once-used 'delete…'.
    if poll "$SID_PY" "history recall: deploy the release" 15; then
      ok "Python ghost is the frecency-best completion ('deploy the release')"
    else
      no "Python ghost was not the frecency-best completion"; forge screen "$SID_PY" | tail -8
    fi
    # Tab accepts: the full recalled prompt lands in the composer, ghost clears.
    forge type "$SID_PY" "$(printf '\t')" --no-newline
    sleep 1
    if forge screen "$SID_PY" | grep -qF "history recall:"; then
      no "Python Tab did not dismiss the recall ghost after accept"; forge screen "$SID_PY" | tail -8
    else
      ok "Python Tab accepts the completion and dismisses the ghost"
    fi
  else
    no "Python seeding never settled to idle (demo turns)"; forge screen "$SID_PY" | tail -20
  fi
else
  no "Python demo TUI never became ready"; forge screen "$SID_PY" | tail -20
fi
forge close "$SID_PY" >/dev/null 2>&1 || true

# ---------------------------------------------------------------------------
# Client B — Rust/ratatui binary against serve FROM Host A (has history.query)
# ---------------------------------------------------------------------------
echo "== Client B: Rust binary + serve (Host A) =="
SEED_BAK=""
seed_hist(){   # write 3 prompts into THIS project's repl_history via the real store
  SLUG_PY='import sys; from pathlib import Path
from amplifier_app_newtui.kernel.prompt_history import PromptHistoryStore
s=PromptHistoryStore(project_dir=Path(sys.argv[1]))
print(s.path)'
  local hp; hp="$(cd "$A" && uv run python -c "$SLUG_PY" "$A" 2>/dev/null)"
  [ -n "$hp" ] || return 1
  if [ -f "$hp" ]; then SEED_BAK="$hp.probe.bak"; cp "$hp" "$SEED_BAK"; fi
  ( cd "$A" && uv run python -c '
import sys
from pathlib import Path
from amplifier_app_newtui.kernel.prompt_history import PromptHistoryStore
s=PromptHistoryStore(project_dir=Path(sys.argv[1]))
for p in ["deploy the release","delete the cache","deploy the release"]:
    s.append(p)
' "$A" ) || return 1
  echo "$hp"
}
restore_hist(){
  local hp="$1"
  [ -n "$hp" ] || return 0
  if [ -n "$SEED_BAK" ] && [ -f "$SEED_BAK" ]; then mv "$SEED_BAK" "$hp";
  elif [ -f "$hp" ]; then rm -f "$hp"; fi
}

if ( cd "$B" && cargo build --quiet ); then
  BIN="$B/target/debug/amplifier-newtui-rs"
  HP="$(seed_hist || true)"
  SID_RS="$(forge new --program /bin/sh --arg=-c \
      --arg "AMPLIFIER_PY_CHECKOUT='$A' exec '$BIN'" \
      --cwd "$A" --tag "$TAG" --cols 120 --rows 40)"
  echo "rust sid=$SID_RS"
  # serve boots a RealRuntime (needs creds) + cold-installs tools — poll on the
  # POST-session.started footer marker ("bundle newtui"), not the booting splash.
  if poll "$SID_RS" "bundle newtui" 300; then
    forge type "$SID_RS" "de" --no-newline
    if poll "$SID_RS" "history recall:" 30; then
      ok "Rust recall ghost appears from serve's history.list for prefix 'de'"
    else
      no "Rust recall ghost never appeared"; forge screen "$SID_RS" | tail -8
    fi
    if poll "$SID_RS" "history recall: deploy the release" 20; then
      ok "Rust ghost is the frecency-best completion from serve"
    else
      no "Rust ghost was not the frecency-best completion"; forge screen "$SID_RS" | tail -8
    fi
  else
    echo "SKIP: Rust serve backend never reached session.started within 300s"
    echo "      (serve needs provider credentials; core_client boot-timeout is a known flake)."
    forge screen "$SID_RS" | tail -20
  fi
  forge close "$SID_RS" >/dev/null 2>&1 || true
  restore_hist "$HP"
else
  no "cargo build failed in Host B"
fi

echo "== summary: pass=$pass fail=$fail =="
[ "$fail" -eq 0 ] || exit 1
