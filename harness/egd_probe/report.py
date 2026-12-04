#!/usr/bin/env python3
"""Aggregate egd_probe results into comparison tables + Markdown reports.

Fail-closed: runs with tests_executed==0 are flagged INVALID and excluded from
rankings. Uses deterministic medians (statistics.median), no network.
Supports --domain simple|complex|feature|discovery and --all (all four).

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


def _receipt_cells(valid: list[dict]) -> tuple[str, str, str]:
    """Return (rule_q, test_first, red_green) summary strings for valid runs."""
    if not valid:
        return "-", "-", "-"
    rule_vals = [x["rule_quality"] for x in valid if x.get("rule_quality") is not None]
    rule_q = f"{_med(rule_vals)}" if rule_vals else "-"
    test_first = (
        f"{sum(1 for x in valid if x.get('test_before_impl'))}/{len(valid)}"
        if any("test_before_impl" in x for x in valid)
        else "-"
    )
    red_green = (
        f"{sum(1 for x in valid if x.get('red_before_green'))}/{len(valid)}"
        if any("red_before_green" in x for x in valid)
        else "-"
    )
    return rule_q, test_first, red_green


def _results_path(domain: str) -> Path:
    return BASE / ("results.json" if domain == "simple" else f"results_{domain}.json")


def _fmt(rows: list[dict]) -> str:
    by: dict[str, list[dict]] = {}
    for r in rows:
        by.setdefault(r["approach"], []).append(r)
    header = (
        "| approach | n | valid | quality | tok_active | tok_in | tok_out "
        "| wall_s | llm | cost_usd | rule_q | test_first | red_green | perfect | nonzero_rc |"
    )
    sep = "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"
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
        rule_q, test_first, red_green = _receipt_cells(valid)
        perfect = sum(1 for x in valid if _perfect(x))
        nonzero_rc = sum(1 for x in items if x.get("agent_rc", 0) not in (0, None))
        lines.append(
            f"| {ap} | {len(items)} | {len(valid)} | {quality} | "
            + " | ".join(cells)
            + f" | {rule_q} | {test_first} | {red_green} | {perfect}/{len(valid)} | {nonzero_rc} |"
        )
    return "\n".join(lines)


def _level_summary(rows: list[dict]) -> str:
    """Aggregate by EGD hierarchy level, not by flat approach name.

    TDD/BDD/ATDD/SbE/egd are all instances of the SAME umbrella practice, so
    the honest comparison is CONTROL vs EGD FAMILY vs BEYOND-EXAMPLES.
    """
    valid = [r for r in rows if r.get("tests_executed", 0) > 0]
    lines = [
        "| level | approaches | n | quality | rule_q | perfect | nonzero_rc "
        "| tok_active | wall_s | cost_usd | test_first | red_green |",
        "|---|---|---|---|---|---|---|---|---|---|---|---|",
    ]
    for label, members in LEVELS:
        items = [r for r in valid if r.get("approach") in members]
        if not items:
            continue
        q = _med([r["quality"] for r in items])
        rule_q, test_first, red_green = _receipt_cells(items)
        perfect = sum(1 for r in items if _perfect(r))
        nonzero = sum(1 for r in items if r.get("agent_rc", 0) not in (0, None))
        tok = _med([r["tokens_active"] for r in items if r.get("tokens_active") is not None])
        wall = _med([r["wall_sec"] for r in items if r.get("wall_sec") is not None])
        cost = _med([r["cost_usd"] for r in items if r.get("cost_usd") is not None])
        lines.append(
            f"| {label} | {', '.join(members)} | {len(items)} | {q} | {rule_q} "
            f"| {perfect}/{len(items)} | {nonzero} | {tok} | {wall} | {cost} | {test_first} | {red_green} |"
        )
    return "\n".join(lines)


def _report(domain: str, rows: list[dict], path: Path | None = None) -> str:
    valid = [r for r in rows if r.get("tests_executed", 0) > 0]
    invalid = [r for r in rows if r.get("tests_executed", 0) == 0]
    path = path or _results_path(domain)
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
    has_receipts = any("test_before_impl" in r for r in valid)
    fidelity_note = (
        "Deterministic process receipts (`test_first`, `red_green`) and "
        "rule-weighted quality (`rule_q`) are recorded from tool-call traces "
        "and JUnitXML grading (ZoomInfo-style binary receipt checks).\n"
        if has_receipts
        else (
            "With n=3 and no process-receipt instrumentation (no tool-call order or "
            "RED→GREEN cycle logs) these numbers measure **outcome and cost, not "
            "process fidelity** — a limitation shared with the ZoomInfo judge "
            "caution documented in the README.\n"
        )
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
        "practice**. Those rituals align *human teams*; `egd_agent` / `egd_judicious` "
        "adapt those 3 big ideas for an LLM — write ONE spec first, then implement "
        "(no staged ceremony). `property` is Pryce's beyond-examples extension. "
        "The real question is control vs. human-ritual EGD vs. agent-adapted EGD "
        "vs. beyond-examples — NOT tdd vs. egd. CONTROL now splits into `baseline` "
        "(implementation only) and `test_after` (self-tests written AFTER the "
        "implementation), isolating *writing self-tests* from EGD's test-first "
        "ritual.\n\n"
        f"{_level_summary(rows)}\n\n"
        "## Per-approach detail (cosmetic differences within the family)\n\n"
        f"{table}\n\n"
        "## Interpretation\n\n"
        "- **quality** = hidden-test pass rate; the median keeps 4 decimals so a "
        "0.9973 run is never disguised as a perfect 1.0. Differences of ~0.07 "
        "with n=3 are one escaped bug, not a reliable ranking.\n"
        "- **rule_q** = mean pass rate across spec rules (avoids raw-count dominance).\n"
        "- **test_first** / **red_green** = ZoomInfo-style deterministic receipts "
        "from `tool_use` traces (`test` written before `impl`; non-zero `pytest` before pass).\n"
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
        "step, formal acceptance table, or none). `egd_agent` / `egd_judicious` test "
        "whether preserving the core EGD ideas while dropping the human ceremony "
        "and addressing positive-test bias improves quality and efficiency.\n"
        f"{fidelity_note}"
    )


def main() -> int:
    ap = argparse.ArgumentParser(description="Aggregate egd_probe results")
    ap.add_argument("--domain", choices=["simple", "complex", "feature", "discovery", "all"], default="simple")
    ap.add_argument("--results", help="override results filename in .storage (e.g. results_feature_hy4.json)")
    args = ap.parse_args()

    domains = ["simple", "complex", "feature", "discovery"] if args.domain == "all" else [args.domain]
    parts = []
    for domain in domains:
        path = BASE / args.results if args.results else _results_path(domain)
        if not path.is_file():
            print(f"no results at {path}", file=sys.stderr)
            return 1
        rows = json.loads(path.read_text(encoding="utf-8"))
        text = _report(domain, rows, path)
        report_name = (
            f"report_{path.stem[len('results_') :]}.md"
            if args.results
            else (f"report_{domain}.md" if domain != "simple" else "report.md")
        )
        out = BASE / report_name
        out.write_text(text, encoding="utf-8")
        parts.append(f"=== {domain} ({path.name}) ===\n{_fmt(rows)}\n\nwrote {out.relative_to(ROOT)}")
    print("\n".join(parts))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
