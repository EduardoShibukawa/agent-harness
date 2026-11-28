#!/usr/bin/env python3
"""Aggregate egd_probe results into comparison tables + Markdown reports.

Fail-closed: runs with tests_executed==0 are flagged INVALID and excluded from
rankings. Uses deterministic medians (statistics.median), no network.
Supports --domain simple|complex|feature and --all (all three).

Honesty rules (from the independent audit):
  * medians keep 4 decimals — rounding to 2 turned 0.9973 into a false 1.0;
  * a run is "perfect" only when tests_failed==0 AND agent_rc==0;
  * non-zero agent_rc (e.g. 124 = timeout) is counted and marked explicitly,
    never silently treated as a clean completion.
"""

from __future__ import annotations

import argparse
import json
import statistics
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BASE = ROOT / ".storage" / "harness" / "egd_probe"
# Honest taxonomy (per Matt Wynne's article): EGD is the umbrella for TDD,
# BDD, ATDD and SbE — they are instances, NOT sibling "approaches" to `egd`.
from prompts import (  # noqa: E402
    APPROACHES,
    BEYOND_EXAMPLES,
    CONTROL,
    EGD_AGENT,
    EGD_FAMILY,
)

LEVELS = [
    ("CONTROL (no examples first)", CONTROL),
    ("EGD FAMILY — human rituals (TDD/BDD/ATDD/SbE/examples)", EGD_FAMILY),
    ("EGD AGENT — all-together, one pass (LLM-adapted)", EGD_AGENT),
    ("BEYOND EXAMPLES (Pryce's fuzz/property extension)", BEYOND_EXAMPLES),
]
ORDER = list(APPROACHES)

FIELDS = (
    ("quality", "quality"),
    ("tokens_active", "tok_active"),
    ("tokens_input", "tok_in"),
    ("tokens_output", "tok_out"),
    ("wall_sec", "wall_s"),
    ("llm_calls", "llm"),
    ("cost_usd", "cost"),
)


def _med(vals: list[float]) -> float:
    """Median with 4 decimals; 2 decimals hid a 0.9973 behind a false 1.0."""
    return round(statistics.median(vals), 4) if vals else 0.0


def _perfect(run: dict) -> bool:
    """True only when every test passed AND the agent exited cleanly.

    A 124 (timeout) run may have tests_executed>0 and quality 0.9973 but is
    still an incomplete run; it must not be reported as a perfect pass.
    """
    return run.get("tests_failed", 0) == 0 and run.get("agent_rc", 0) == 0


def _rc_label(run: dict) -> str:
    rc = run.get("agent_rc", 0)
    return f"rc={rc}" if rc not in (0, None) else "rc=0"


def _results_path(domain: str) -> Path:
    return BASE / ("results.json" if domain == "simple" else f"results_{domain}.json")


def _fmt(rows: list[dict]) -> str:
    by: dict[str, list[dict]] = {}
    for r in rows:
        by.setdefault(r["approach"], []).append(r)
    header = (
        "| approach | n | valid | quality | tok_active | tok_in | tok_out "
        "| wall_s | llm | cost_usd | perfect | nonzero_rc |"
    )
    sep = "|---|---|---|---|---|---|---|---|---|---|---|---|"
    lines = [header, sep]
    for ap in ORDER + sorted(set(by) - set(ORDER)):
        items = by.get(ap, [])
        if not items:
            continue
        valid = [x for x in items if x.get("tests_executed", 0) > 0]
        cells = (
            [f"{_med([v[k] for v in valid if v.get(k) is not None])}" for k, _ in FIELDS[1:]]
            if valid
            else ["-"] * len(FIELDS[1:])
        )
        quality = _med([x["quality"] for x in valid]) if valid else 0.0
        perfect = sum(1 for x in valid if _perfect(x))
        nonzero_rc = sum(1 for x in items if x.get("agent_rc", 0) not in (0, None))
        lines.append(
            f"| {ap} | {len(items)} | {len(valid)} | {quality} | "
            + " | ".join(cells)
            + f" | {perfect}/{len(valid)} | {nonzero_rc} |"
        )
    return "\n".join(lines)


def _level_summary(rows: list[dict]) -> str:
    """Aggregate by EGD hierarchy level, not by flat approach name.

    TDD/BDD/ATDD/SbE/egd are all instances of the SAME umbrella practice, so
    the honest comparison is CONTROL vs EGD FAMILY vs BEYOND-EXAMPLES.
    """
    valid = [r for r in rows if r.get("tests_executed", 0) > 0]
    lines = [
        "| level | approaches | n | quality | perfect | nonzero_rc | tok_active | wall_s | cost_usd |",
        "|---|---|---|---|---|---|---|---|---|",
    ]
    for label, members in LEVELS:
        items = [r for r in valid if r.get("approach") in members]
        if not items:
            continue
        q = _med([r["quality"] for r in items])
        perfect = sum(1 for r in items if _perfect(r))
        nonzero = sum(1 for r in items if r.get("agent_rc", 0) not in (0, None))
        tok = _med([r["tokens_active"] for r in items if r.get("tokens_active") is not None])
        wall = _med([r["wall_sec"] for r in items if r.get("wall_sec") is not None])
        cost = _med([r["cost_usd"] for r in items if r.get("cost_usd") is not None])
        lines.append(
            f"| {label} | {', '.join(members)} | {len(items)} | {q} "
            f"| {perfect}/{len(items)} | {nonzero} | {tok} | {wall} | {cost} |"
        )
    return "\n".join(lines)


def _report(domain: str, rows: list[dict]) -> str:
    valid = [r for r in rows if r.get("tests_executed", 0) > 0]
    invalid = [r for r in rows if r.get("tests_executed", 0) == 0]
    path = _results_path(domain)
    table = _fmt(rows)
    ntests = max((r.get("tests_executed", 0) for r in valid), default=0)
    nonzero = [r for r in rows if r.get("agent_rc", 0) not in (0, None)]
    rc_note = (
        " **Nonzero `agent_rc` runs (marked in the `nonzero_rc` column) are "
        "incomplete executions** (e.g. `124` = timeout at 480s); their partial "
        "quality is still shown but they are never counted as perfect passes.\n\n"
        if nonzero
        else "\n\n"
    )
    return (
        f"# EGD Probe — {domain} domain\n\n"
        f"Generated from `{path.relative_to(ROOT)}` "
        f"({len(rows)} runs, {len(valid)} valid, {len(invalid)} invalid, "
        f"up to {ntests} hidden tests per run).\n\n"
        f"Fail-closed rule: `tests_executed > 0`; invalid runs excluded from "
        f"medians. `perfect` counts runs with `tests_failed==0 AND agent_rc==0`; "
        f"medians keep 4 decimals (a 0.9973 must not render as 1.0).{rc_note}"
        "## Comparison by EGD level (the honest framing)\n\n"
        "Per Matt Wynne's article, **TDD/BDD/ATDD/SbE are all the SAME umbrella "
        "practice**. Those rituals align *human teams*; `egd_agent` is the same "
        "3 big ideas adapted for an LLM — write ONE spec with examples+acceptance+"
        "invariants first, then implement in one pass (no staged ceremony). "
        "`property` is Pryce's beyond-examples extension. The real question is "
        "control vs. human-ritual EGD vs. agent-adapted EGD vs. beyond-examples "
        "— NOT tdd vs. egd.\n\n"
        f"{_level_summary(rows)}\n\n"
        "## Per-approach detail (cosmetic differences within the family)\n\n"
        f"{table}\n\n"
        "## Interpretation\n\n"
        "- **quality** = hidden-test pass rate; the median keeps 4 decimals so a "
        "0.9973 run is never disguised as a perfect 1.0. Differences of ~0.07 "
        "with n=3 are one escaped bug, not a reliable ranking.\n"
        "- **perfect** = runs with `tests_failed==0 AND agent_rc==0` out of valid "
        "runs; a partial/timeout run is never a perfect pass.\n"
        "- **nonzero_rc** = runs whose agent exited non-zero (e.g. `124` timeout); "
        "counted and shown, not silently treated as clean.\n"
        "- **tok_active** = input + output + reasoning tokens from `step_finish`.\n"
        "- **wall_s** = end-to-end model call time (excludes grading).\n"
        "- **llm** = `step_finish` events (one per model step).\n\n"
        "Within a domain all arms share the same model, timeout, domain spec and "
        "hidden suite; only the development *process prompt* differs. Within the "
        "EGD family the approaches differ only in ritual (Gherkin, explicit RED "
        "step, formal acceptance table, or none). `egd_agent` tests whether "
        "preserving the examples/acceptance/invariants ideas while dropping the "
        "human ceremony keeps quality but recovers the control's efficiency.\n"
        "With n=3 and no process-receipt instrumentation (no tool-call order or "
        "RED→GREEN cycle logs) these numbers measure **outcome and cost, not "
        "process fidelity** — a limitation shared with the ZoomInfo judge "
        "caution documented in the README.\n"
    )


def main() -> int:
    ap = argparse.ArgumentParser(description="Aggregate egd_probe results")
    ap.add_argument("--domain", choices=["simple", "complex", "feature", "all"], default="simple")
    args = ap.parse_args()

    domains = ["simple", "complex", "feature"] if args.domain == "all" else [args.domain]
    parts = []
    for domain in domains:
        path = _results_path(domain)
        if not path.is_file():
            print(f"no results at {path}", file=sys.stderr)
            return 1
        rows = json.loads(path.read_text(encoding="utf-8"))
        text = _report(domain, rows)
        out = BASE / (f"report_{domain}.md" if domain != "simple" else "report.md")
        out.write_text(text, encoding="utf-8")
        parts.append(f"=== {domain} ===\n{_fmt(rows)}\n\nwrote {out.relative_to(ROOT)}")
    print("\n".join(parts))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
