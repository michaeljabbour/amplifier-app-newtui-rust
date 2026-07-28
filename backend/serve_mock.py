#!/usr/bin/env python3
"""Protocol backend shim — the stand-in for a `serve` mode in *this repo's*
Python kernel. It owns the turn loop and speaks a bidirectional line protocol:

  submissions IN  (stdin, one JSON/line):  {"op":"submit","text":...}
                                           {"op":"steer","text":...}
                                           {"op":"approve","granted":bool}
                                           {"op":"decision","decision_id":...,"answer":...}
                                           {"op":"interrupt"}
  events OUT      (stdout, one JSON/line):  the app's schema-v1 envelope —
     {"schema_version":1,"sequence":N,"timestamp":T,"type":"runtime.event",
      "event":{"kind":...}}  plus session.started.

In the real thing the turn loop body below is replaced by calls into
`amplifier_app_newtui.kernel` (RealRuntime.submit / ApprovalBroker / the
normalized UIEvent stream) — which wraps amplifier-core. **amplifier-core is
never modified**; this process is purely a client of its existing Python API,
exactly as the interactive Textual app is today. The Rust front-end, in turn, is
a pure client of *this* protocol.
"""
# Defer annotation evaluation so this stdlib-only shim runs under any
# python3 the caller has on PATH (e.g. macOS system /usr/bin/python3 3.9,
# which would otherwise choke on `dict | None` at def time).
from __future__ import annotations

import json
import os
import sys
import time

_seq = 0
DELAY = float(os.environ.get("AMPLIFIER_MOCK_DELAY", "0.01"))


def _emit(obj: dict) -> None:
    global _seq
    _seq += 1
    obj = {"schema_version": 1, "sequence": _seq, "timestamp": time.time(), **obj}
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()


def event(kind: str, **fields) -> None:
    _emit({"type": "runtime.event", "event": {"kind": kind, **fields}})


def boot_progress(action: str, detail: str) -> None:
    """The exact boot-phase record kernel/serve.py emits from RealRuntime's
    ``on_progress`` (no sequence/timestamp — it precedes the session)."""
    sys.stdout.write(json.dumps({"schema_version": 1, "type": "boot.progress",
                                 "action": action, "detail": detail}) + "\n")
    sys.stdout.flush()


def read_op() -> dict | None:
    line = sys.stdin.readline()
    if not line:
        return None
    line = line.strip()
    if not line:
        return {}
    try:
        return json.loads(line)
    except json.JSONDecodeError:
        return {}


CONTEXT_WINDOW = 200_000
"""The app's effective context window (kernel compaction.max_tokens); the
% denominator kernel/context_meter.py uses."""


def context_state(context_tokens: int, cost_usd: str = "0", *,
                  cost_estimated: bool = False) -> None:
    """The context/cost meter snapshot kernel/serve.py pushes once per
    provider response (and on {"op":"context.get"}) — ContextMeter.snapshot():
    context tokens used + the true % of the real window. A known window here,
    so ``context_pct`` is the whole-number round(tokens/window*100)."""
    pct = round(context_tokens / CONTEXT_WINDOW * 100)
    _emit({
        "type": "context.state",
        "session_id": "core-01",
        "model": "claude-sonnet-4-5",
        "context_tokens": context_tokens,
        "input_tokens": None,
        "output_tokens": None,
        "cache_read": None,
        "cache_write": None,
        "context_window": CONTEXT_WINDOW,
        "window_source": "compaction",
        "context_pct": pct,
        "cost_usd": cost_usd,
        "cost_estimated": cost_estimated,
    })


def usage_event(event_id: str, **fields) -> None:
    """One ``provider_response_usage`` in the exact shape kernel/serve.py puts
    on the wire (pydantic ``model_dump(mode="json")`` of ProviderResponseUsage:
    full envelope, ``cost_usd`` null unless the provider reported one), followed
    by the ``context.state`` the serve pump pushes for that response."""
    input_tokens = fields.get("input_tokens", 0)
    output_tokens = fields.get("output_tokens", 0)
    cache_read = fields.get("cache_read", 0)
    cache_write = fields.get("cache_write", 0)
    event(
        "provider_response_usage",
        event_id=event_id,
        session_id="core-01",
        parent_id=None,
        ts=time.time(),
        input_tokens=input_tokens,
        output_tokens=output_tokens,
        cache_read=cache_read,
        cache_write=cache_write,
        model=fields.get("model", "claude-sonnet-4-5"),
        cost_usd=fields.get("cost_usd"),
    )
    # Advance the meter exactly as the real pump does: the snapshot’s
    # occupancy is THIS response’s summed tokens (donor last.tokens.* sum).
    context_state(input_tokens + output_tokens + cache_read + cache_write,
                  cost_usd=fields.get("cost_usd") or "0")


_steers: list[str] = []
"""Mid-turn ``steer`` ops received while the turn was parked — the mock's
stand-in for RealRuntime's SteeringQueue (kernel/serve.py routes the op
into ``runtime.steering``)."""

_decisions: dict[str, str] = {}
"""Answered deferred decisions from the ``decision`` op — the mock's
stand-in for ``runtime.needs_you.answer`` (kernel/serve.py's decision arm).
The next turn's step boundary injects them, like the StepBoundaryBridge."""

HEREDOC_COMMAND = "cat > /tmp/diag/build2.py <<'PY'\n" + "\n".join(
    f"print({n})" for n in range(1, 15)
) + "\nPY"
"""The risky auto-mode write: a 14-line heredoc (the user-reported raw
sprawl shape) — its digest is ``write /tmp/diag/build2.py (heredoc, 14
lines)``."""

DEFER_REASON = "outside configured project boundary without explicit authorization"
"""The OfflineAutoClassifier's verbatim deny reason for an unauthorized
out-of-project write (kernel/governance_hook.py)."""


def apply_steers() -> list[str]:
    """Step boundary: apply queued mid-turn steers with the exact narration
    shape kernel/runtime.py ``RealRuntime._steer_applied`` puts on the wire
    (a durable ContentBlockEnd text block with the narration role marker)."""
    applied: list[str] = []
    while _steers:
        text = _steers.pop(0)
        applied.append(text)
        event("content_block_end", session_id="core-01", block_type="text",
              block={"type": "text", "text": f"Applying steer: {text}",
                     "demo_role": "narration"})
    return applied


def tool_call(index: int, tool: str, tool_input: dict, result: dict | None = None) -> None:
    """One tool:pre/tool:post pair, correlated by tool_call_id exactly as the
    real runtime emits them (the reducer folds them into its burst digest)."""
    call_id = f"call-{index}"
    event("tool_pre", tool_name=tool, tool_call_id=call_id, tool_input=tool_input)
    time.sleep(DELAY)
    event("tool_post", tool_name=tool, tool_call_id=call_id,
          tool_input=tool_input, result=result or {"status": "ok"})


def run_auto_turn(prompt: str) -> str:
    """An auto-mode turn whose risky write is deferred to the needs-you
    queue — the exact event shape the real kernel emits: governance defers
    FIRST (the decision notification, with the additive question/reason/
    choices/action detail kernel/runtime.py stamps), THEN denies (the
    approval_denied record), and the turn continues to completion."""
    event("prompt_submit", prompt=prompt, mode="auto")
    time.sleep(DELAY)
    question = f"Allow {HEREDOC_COMMAND}?"
    event(
        "notification",
        message=f"decision deferred to queue · {question}",
        level="decision",
        source="needs_you",
        decision_id="decision-1",
        question=question,
        reason=DEFER_REASON,
        choices=["Allow once", "Allow always", "Deny"],
        highlight="",
        action=HEREDOC_COMMAND,
    )
    time.sleep(DELAY)
    event(
        "approval_denied",
        prompt=question,
        command=HEREDOC_COMMAND,
        reason=f"Denied by trust policy: {DEFER_REASON}.",
        continuation="continuing without the write",
    )
    time.sleep(DELAY)
    response = "Diagnostics ran; the /tmp write is waiting in your decision queue."
    event("stream_block_start", block_type="text")
    event("stream_block_delta", text=response)
    event("stream_block_end")
    usage_event("ev-usage-auto", input_tokens=400, output_tokens=60)
    event("prompt_complete", response=response, files_changed=0, diffstat="")
    return response


def run_followup_turn(prompt: str) -> str:
    """The turn after a `decision` op: its first step boundary injects the
    answered decisions, exactly as the StepBoundaryBridge consumes
    ``needs_you.consume_answered()`` at the next provider:request."""
    event("prompt_submit", prompt=prompt, mode="auto")
    time.sleep(DELAY)
    applied = [f"{decision_id}: {answer}" for decision_id, answer in _decisions.items()]
    _decisions.clear()
    response = (
        "Applied your answered decisions: " + "; ".join(applied) + "."
        if applied
        else "No answered decisions to apply."
    )
    event("stream_block_start", block_type="text")
    event("stream_block_delta", text=response)
    event("stream_block_end")
    usage_event("ev-usage-followup", input_tokens=200, output_tokens=30)
    event("prompt_complete", response=response, files_changed=0, diffstat="")
    return response


def run_turn(prompt: str) -> str:
    """A scripted turn in the REAL event vocabulary (kernel/events.py kinds),
    incl. an approval that PARKS until the UI answers over the protocol. This is
    exactly what kernel/serve.py emits from a live RealRuntime turn."""
    event("prompt_submit", prompt=prompt, mode="chat")
    time.sleep(DELAY)
    event("notification", message="Thinking…", level="info")
    time.sleep(DELAY)
    # 3 file reads + 2 shell commands → digest "Read 3 files · ran 2 shell commands".
    tool_call(1, "read_file", {"path": "src/app.py"})
    tool_call(2, "read_file", {"path": "src/router.py"})
    tool_call(3, "read_file", {"path": "tests/test_app.py"})
    tool_call(4, "bash", {"command": "pytest -q"})
    tool_call(5, "bash", {"command": "ruff check ."})
    time.sleep(DELAY)
    # First provider response of the turn (the planning/tool round).
    usage_event("ev-usage-1", input_tokens=1200, output_tokens=340,
                cache_read=800, cache_write=100)
    time.sleep(DELAY)

    # Park on approval: emit the ticket-bearing record (the one `run` can't), then
    # block for the UI's decision routed back by ticket id. A `steer` op that
    # arrives while parked queues, exactly as kernel/serve.py enqueues it into
    # RealRuntime.steering while a turn is in flight.
    _emit({"schema_version": 1, "type": "approval.required",
           "ticket_id": "approval-1", "prompt": "write_file src/health.py",
           "options": ["Allow once", "Allow always", "Deny"]})
    granted = False
    while True:
        decision = read_op()
        if decision is None:
            break  # stdin closed mid-park — fail closed (deny)
        if decision.get("op") == "steer":
            _steers.append(str(decision.get("text", "")))
            continue
        if decision.get("op") == "approve":
            granted = str(decision.get("choice", "")).startswith("Allow")
        break

    # The next step boundary after the park: queued steers apply here (the
    # StepBoundaryBridge consumes one per provider:request in the real thing).
    steered = apply_steers()
    steer_suffix = (
        " I also applied your steer: " + "; ".join(steered) + "." if steered else ""
    )

    if not granted:
        event("notification", message="Denied — continuing without the write", level="warn")
        # The denied write is a tool:pre/post pair whose post carries the
        # denial (status/reason/continuation) — the durable ⊘ blocked line.
        tool_call(6, "write_file", {"path": "src/health.py"},
                  {"status": "denied", "reason": "denied by user",
                   "continuation": "continuing without the write"})
        response = "Understood — I left the endpoint out." + steer_suffix
        event("stream_block_start", block_type="text")
        for w in response.split():
            event("stream_block_delta", text=w + " ")
            time.sleep(DELAY)
        event("stream_block_end")
        usage_event("ev-usage-denied", input_tokens=600, output_tokens=80)
        event("prompt_complete", response=response, files_changed=0, diffstat="")
        return response

    tool_call(6, "write_file",
              {"path": "src/health.py",
               "content": "def health():\n    return {\"status\": \"ok\"}\n"})
    time.sleep(DELAY)
    response = (
        "I've added a `/health` endpoint that returns 200 with a JSON status "
        "body, wired it into the router, and covered it with a test." + steer_suffix
    )
    event("stream_block_start", block_type="text")
    for w in response.split():
        event("stream_block_delta", text=w + " ")
        time.sleep(DELAY)
    event("stream_block_end")
    # Final provider response (the streamed answer round).
    usage_event("ev-usage-2", input_tokens=900, output_tokens=120)
    event("prompt_complete", response=response, files_changed=1, diffstat="+18/−0")
    return response


def main() -> None:
    # Boot phases land BEFORE session.started, exactly as kernel/serve.py's
    # on_progress reports RealRuntime's start (module names on the splash
    # while amplifier loads, instead of a blank screen).
    boot_progress("loading", "newtui")
    boot_progress("installing_package", "tool-bash")
    boot_progress("creating", "session")
    _emit({
        "type": "session.started",
        "session_id": "core-01",
        "bundle": "newtui",
        "model": "claude-sonnet-4-5",
    })
    while True:
        op = read_op()
        if op is None:  # stdin closed → shut down
            break
        if op.get("op") == "submit":
            text = str(op.get("text", ""))
            if "diagnostics" in text:
                response = run_auto_turn(text)
            elif "continue" in text:
                response = run_followup_turn(text)
            else:
                response = run_turn(text)
            _emit({"schema_version": 1, "type": "turn.completed",
                   "session_id": "core-01", "response": response})
        elif op.get("op") == "decision":
            # kernel/serve.py's decision arm: answer the parked needs-you
            # item; the next step boundary injects it.
            decision_id = str(op.get("decision_id", ""))
            answer = str(op.get("answer", ""))
            if decision_id and answer:
                _decisions[decision_id] = answer
        elif op.get("op") == "interrupt":
            event("notice", text="interrupted")
        # other ops ignored in the mock


if __name__ == "__main__":
    main()
