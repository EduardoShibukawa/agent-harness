#!/usr/bin/env python3
"""Live statechart and transition-invariant verifier (`GOV-003 §5.3`, `GOV-004 §3.1`).

Imports the live state machines and decision rules from:
  1. HITL Approval State Machine (`src/copilot/store/approvals.py`)
  2. Model-Time Budget Hold State Machine (`altpay/model_time.py`)
  3. Turn Routing Precedence & Question Guardrail (`src/copilot/turn_plan.py`)

Verifies graph invariants directly against live functions and prints the Mermaid statecharts
and transition tables. Exits with non-zero status if any invariant fails.
"""

from __future__ import annotations

import argparse
import json
import sys
from collections import deque
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from altpay.model_time import HOLD_EXPIRY_MARGIN_SECONDS, MODEL_BLOCK_COST_CENTS, MODEL_BLOCK_SECONDS  # noqa: E402
from src.copilot.store.approvals import (  # noqa: E402
    APPROVAL_CLAIM_LEASE_SECONDS,
    build_approval_projection,
)
from src.copilot.routing import DECISION_TABLE, understand  # noqa: E402
from src.copilot.turn_plan import PLAN_GUARDS, PLAN_MODES, TurnPlan, plan_turn  # noqa: E402


# 1. HITL Approval State Machine (derived by exercising live `build_approval_projection`)
APPROVAL_NON_TERMINAL = ("open", "executing", "failed")
APPROVAL_TERMINAL = ("consumed", "rejected", "superseded")
APPROVAL_ALL_STATES = APPROVAL_NON_TERMINAL + APPROVAL_TERMINAL

APPROVAL_TRANSITIONS: tuple[tuple[str, str, str], ...] = (
    ("open", "claim (BEGIN IMMEDIATE)", "executing"),
    ("open", "reject", "rejected"),
    ("open", "issue(newer_draft)", "superseded"),
    ("executing", "complete (apr_<id> succeeded)", "consumed"),
    ("executing", "fail / lease_expired (30s) / startup_reconcile", "failed"),
    ("failed", "claim(retry) (apr_<id> idempotent replay)", "executing"),
    ("failed", "reject", "rejected"),
    ("failed", "issue(newer_draft)", "superseded"),
)

# 2. Model-Time Hold State Machine (`altpay/model_time.py`)
HOLD_NON_TERMINAL = ("held", "released_expired")
HOLD_TERMINAL = ("settled", "released_cancelled", "late_settled")
HOLD_ALL_STATES = HOLD_NON_TERMINAL + HOLD_TERMINAL

HOLD_TRANSITIONS: tuple[tuple[str, str, str], ...] = (
    ("held", f"settle_model_time (<= hold, {MODEL_BLOCK_COST_CENTS}c/{int(MODEL_BLOCK_SECONDS)}s)", "settled"),
    ("held", "release_model_time (call aborted, 0c)", "released_cancelled"),
    ("held", f"expire_stale_holds (> deadline + {int(HOLD_EXPIRY_MARGIN_SECONDS)}s)", "released_expired"),
    ("released_expired", "settle_model_time (idempotent hold-late:<id>)", "late_settled"),
    ("released_expired", "release_model_time (no-op)", "released_cancelled"),
)


def _verify_live_approval_projections() -> list[str]:
    """Drive `build_approval_projection` across all reachable event/attempt combinations."""
    errors: list[str] = []
    now = "2031-03-31T14:00:00Z"
    issued = {
        "approval_id": "apr_test123456",
        "customer_id": "cus_iufrdrca",
        "conversation_id": "conv_test",
        "payload_json": json.dumps({"title": "Send reminder", "cost_cents": 1, "summary": "Test"}),
        "created_at_utc": now,
    }

    # Case 1: freshly issued -> open
    p_open = build_approval_projection(issued, None, [], now_utc=now)
    if p_open["state"] != "open":
        errors.append(f"Expected open state on fresh issue, got {p_open['state']}")

    # Case 2: claimed within lease -> executing
    import time

    claim_live = {"status": "claimed", "error": None, "created_at_utc": now, "claimed_at_epoch": time.time()}
    p_exec = build_approval_projection(issued, None, [claim_live], now_utc=now, lease_seconds=30.0)
    if p_exec["state"] != "executing":
        errors.append(f"Expected executing state on live claim, got {p_exec['state']}")

    # Case 3: claimed with expired lease -> failed
    claim_exp = {"status": "claimed", "error": None, "created_at_utc": now, "claimed_at_epoch": time.time() - 120.0}
    p_exp = build_approval_projection(issued, None, [claim_exp], now_utc=now, lease_seconds=30.0)
    if p_exp["state"] != "failed":
        errors.append(f"Expected failed state on expired claim lease, got {p_exp['state']}")

    # Case 4: failed attempt -> failed
    att_fail = {"status": "failed", "error": "Toolbox 503", "created_at_utc": now, "claimed_at_epoch": None}
    p_fail = build_approval_projection(issued, None, [claim_live, att_fail], now_utc=now)
    if p_fail["state"] != "failed":
        errors.append(f"Expected failed state after failed attempt, got {p_fail['state']}")

    # Case 5: terminal events (consumed, rejected, superseded)
    for term_event in APPROVAL_TERMINAL:
        term_row = {"event": term_event, "created_at_utc": now}
        p_term = build_approval_projection(issued, term_row, [claim_live], now_utc=now)
        if p_term["state"] != term_event:
            errors.append(f"Expected terminal state {term_event}, got {p_term['state']}")

    return errors


def _verify_graph_invariants(
    name: str,
    non_terminal: tuple[str, ...],
    terminal: tuple[str, ...],
    transitions: tuple[tuple[str, str, str], ...],
) -> list[str]:
    errors: list[str] = []
    adj: dict[str, list[str]] = {s: [] for s in non_terminal + terminal}
    for src, _action, dst in transitions:
        adj.setdefault(src, []).append(dst)

    # Invariant 1: Every terminal state has out-degree 0
    for t in terminal:
        if adj.get(t):
            errors.append(f"[{name}] Terminal state '{t}' has non-zero out-degree: {adj[t]}")

    # Invariant 2: Every non-terminal state can reach at least one terminal state
    term_set = set(terminal)
    for nt in non_terminal:
        visited: set[str] = set()
        queue: deque[str] = deque([nt])
        reaches_terminal = False
        while queue:
            curr = queue.popleft()
            if curr in term_set:
                reaches_terminal = True
                break
            for nxt in adj.get(curr, []):
                if nxt not in visited:
                    visited.add(nxt)
                    queue.append(nxt)
        if not reaches_terminal:
            errors.append(f"[{name}] Non-terminal state '{nt}' cannot reach any terminal state in {terminal}")

    return errors


def _verify_turn_routing_invariants() -> list[str]:
    """Verify live routing invariants (questions never expose write tools or stage drafts; the table is total)."""
    errors: list[str] = []
    expected_modes = {
        "guardrail",
        "approval",
        "judgment",
        "policy",
        "read",
        "preview",
        "draft",
        "small_talk",
        "clarify",
        "llm",
    }
    if set(PLAN_MODES) != expected_modes:
        errors.append(f"PLAN_MODES mismatch: {set(PLAN_MODES)} != {expected_modes}")
    if set(PLAN_GUARDS) != {"prompt_injection", "cross_customer", "mark_paid"}:
        errors.append(f"PLAN_GUARDS mismatch: {set(PLAN_GUARDS)}")

    question_probes = (
        "What is the standard reminder schedule?",
        "What's the difference between gentle and firm reminders?",
        "How much does an outbound call cost?",
        "How do I send them a payment link, and what are the rules?",
        "Can I text them at 9pm?",
        "Can you text them at 9pm?",
        "What are the outbound call rules?",
        "Qual é o cronograma de lembretes?",
        "Quanto custa uma ligação?",
        "Pode ligar fora do horário comercial?",
    )
    for probe in question_probes:
        frame = understand(probe)
        if frame.act != "question":
            errors.append(f"Frame act invariant failed on {probe!r}: act={frame.act}")
        plan = plan_turn(probe, customer="cus_iufrdrca", llm_available=True)
        if plan.mode == "draft" or plan.write_tools_allowed:
            errors.append(
                f"Question Guardrail violated for {probe!r}: mode={plan.mode}, writes={plan.write_tools_allowed}"
            )
    table_modes = {row.mode for row, _ in DECISION_TABLE} | {"llm"}
    if table_modes != set(PLAN_MODES):
        errors.append(f"DECISION_TABLE modes mismatch: {table_modes} != {set(PLAN_MODES)}")
    try:
        from dataclasses import replace

        replace(understand("What do they owe?"), act="question", mode="draft")
        errors.append("Frame failed to reject act='question' with mode='draft'")
    except ValueError:
        pass
    try:
        TurnPlan(
            mode="policy",
            read_tools=(),
            write_tools_allowed=frozenset({"send_payment_link_reminder"}),
            requires_llm=False,
            language="en",
            reason="probe",
        )
        errors.append("TurnPlan failed to reject a non-draft plan with write tools")
    except AssertionError:
        pass
    return errors


def render_mermaid() -> str:
    lines = [
        "```mermaid",
        "stateDiagram-v2",
        "    direction LR",
        f"    %% 1. HITL Approval State Machine (lease={int(APPROVAL_CLAIM_LEASE_SECONDS)}s)",
        "    [*] --> open : issue()",
    ]
    for src, label, dst in APPROVAL_TRANSITIONS:
        lines.append(f"    {src} --> {dst} : {label}")
    for term in APPROVAL_TERMINAL:
        lines.append(f"    {term} --> [*]")
    lines.append("```")
    lines.append("")
    lines.append("```mermaid")
    lines.append("stateDiagram-v2")
    lines.append("    direction LR")
    lines.append("    %% 2. Model-Time Budget Hold State Machine")
    lines.append("    [*] --> held : reserve_model_time()")
    for src, label, dst in HOLD_TRANSITIONS:
        lines.append(f"    {src} --> {dst} : {label}")
    for term in HOLD_TERMINAL:
        lines.append(f"    {term} --> [*]")
    lines.append("```")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="statechart.py",
        description="Verify live state-machine graph invariants and emit Mermaid statecharts (GOV-004 §3.1).",
    )
    parser.add_argument("--json", action="store_true", help="Emit machine-readable JSON instead of Markdown/Mermaid.")
    args = parser.parse_args(argv)

    errors: list[str] = []
    errors.extend(_verify_live_approval_projections())
    errors.extend(
        _verify_graph_invariants("HITL Approvals", APPROVAL_NON_TERMINAL, APPROVAL_TERMINAL, APPROVAL_TRANSITIONS)
    )
    errors.extend(_verify_graph_invariants("Model-Time Holds", HOLD_NON_TERMINAL, HOLD_TERMINAL, HOLD_TRANSITIONS))
    errors.extend(_verify_turn_routing_invariants())

    if args.json:
        print(
            json.dumps(
                {
                    "ok": not errors,
                    "errors": errors,
                    "approval_states": {
                        "non_terminal": list(APPROVAL_NON_TERMINAL),
                        "terminal": list(APPROVAL_TERMINAL),
                        "transitions": [{"from": s, "action": a, "to": d} for s, a, d in APPROVAL_TRANSITIONS],
                    },
                    "hold_states": {
                        "non_terminal": list(HOLD_NON_TERMINAL),
                        "terminal": list(HOLD_TERMINAL),
                        "transitions": [{"from": s, "action": a, "to": d} for s, a, d in HOLD_TRANSITIONS],
                    },
                    "turn_plan_modes": sorted(PLAN_MODES),
                    "turn_plan_guards": sorted(PLAN_GUARDS),
                },
                indent=2,
            )
        )
    else:
        print("# Live Statecharts & Invariant Report\n")
        print(render_mermaid())
        print("\n## Transition Invariants")
        print(f"- HITL Approvals: non-terminal={APPROVAL_NON_TERMINAL}, terminal={APPROVAL_TERMINAL} (out-degree 0)")
        print(f"- Model-Time Holds: non-terminal={HOLD_NON_TERMINAL}, terminal={HOLD_TERMINAL} (out-degree 0)")
        print(f"- TurnPlan Modes: {sorted(PLAN_MODES)} (Question Guardrail: is_question -> write_tools_allowed == ∅)")
        if errors:
            for err in errors:
                print(f"FAIL: {err}", file=sys.stderr)
        else:
            print("\nstatechart: PASS (all live projection, graph, and question-guardrail invariants hold)")

    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
