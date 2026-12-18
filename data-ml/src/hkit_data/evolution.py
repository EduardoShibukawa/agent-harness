"""SPEC-H60 T01 — read existing ``.storage/`` artifacts, group recurring problems by
mechanism and classify each as project craft, core defect or unclear. Writes only
``.storage/orchestrator/evolution_report.json``; unclear findings are never auto-changed.
"""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path
from typing import Any

from hkit_data.medallion import redact_text

SCHEMA_VERSION = "project-evolution/1"
PROJECT, CORE, UNCLEAR = "project", "core", "unclear"
SOURCES = ("receipt", "verify", "hook_denial", "review", "cost")
REPORT_REL = ".storage/orchestrator/evolution_report.json"
SEVERITIES = frozenset({"warn", "error"})
DETAIL_LIMIT = 400
JSON_SOURCES = (
    ("receipt", ".storage/receipts/*.json"),
    ("verify", ".storage/verify/runs/*.json"),
    ("review", ".storage/judge/*.json"),
)
HOOK_EVENTS = ".storage/harness/hook_events.jsonl"
RUNS_DIR = ".storage/harness/runs"

# Fixed safety floor: a recurring failure in these families is a core defect.
CORE_RULES = re.compile(
    r"HG-BRONZE|HG-SECRET|HG-LOOP|HG-CIRCUIT|HG-NO-VERIFY-BYPASS|HG-COMMIT"
    r"|HG-DONE-NO-RECEIPT|HG-RED-|HG-FROZEN-TEST"
)
# Project craft a repo tunes in its own config, conventions, skills and checks.
PROJECT_RULES = re.compile(
    r"HG-CONFIG|HG-PACK|HG-DOC|HG-CURATE|HG-CONTEXT-BUDGET|HG-DESIGN"
    r"|HG-AC-|HG-SCOPE|HG-EDIT|HG-RATCHET"
)
EXPLICIT = {"receipt:fail": PROJECT, "cost:over-budget": PROJECT}
RATIONALE = {
    PROJECT: "project craft: config, conventions/rules, skills, hooks/checks",
    CORE: "fixed safety floor or core defect behavior",
    UNCLEAR: "no rule matched; report only, never auto-change",
}


def _read(path: Path) -> Any:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None


def _int(value: Any) -> int:
    return int(value) if isinstance(value, (int, float)) and not isinstance(value, bool) else 0


def _event(source: str, mechanism: str, detail: Any, ref: str) -> dict[str, Any]:
    redacted, _ = redact_text(str(detail or ""))
    return {"source": source, "mechanism": mechanism, "detail": redacted[:DETAIL_LIMIT], "ref": ref}


def _severity(nodes: Any) -> list[dict[str, Any]]:
    return [n for n in nodes or [] if isinstance(n, dict) and n.get("severity") in SEVERITIES]


def _extract(kind: str, data: Any, ref: str) -> list[dict[str, Any]]:
    """Problem nodes of one parsed artifact; PASS receipts and clean reports return none."""
    if kind == "receipt":
        if isinstance(data, dict) and data.get("verdict") == "FAIL":
            return [_event("receipt", "receipt:fail", data.get("summary"), ref)]
        return []
    if not isinstance(data, dict):
        return []
    if kind == "verify":
        pairs = [(node, "rule_id", "message") for node in _severity(data.get("findings"))]
    else:
        verdict = data.get("validation_verdict")
        findings = verdict.get("findings") if isinstance(verdict, dict) else None
        pairs = [(node, "code", "message") for node in _severity(findings)]
        gates = [g for g in data.get("hard_gates") or [] if isinstance(g, dict)]
        pairs += [(g, "id", "evidence") for g in gates if g.get("status") == "FAIL"]
    return [
        _event(kind, f"{kind}:{node.get(key) or 'unknown'}", node.get(field), ref)
        for node, key, field in pairs
    ]


def _json_events(repo: Path) -> tuple[list[dict[str, Any]], int]:
    events: list[dict[str, Any]] = []
    malformed = 0
    for kind, pattern in JSON_SOURCES:
        for path in sorted(repo.glob(pattern)):
            data = _read(path)
            if data is None:
                malformed += 1
                continue
            events.extend(_extract(kind, data, str(path.relative_to(repo))))
    return events, malformed


def _hook_events(repo: Path) -> tuple[list[dict[str, Any]], int]:
    path = repo / HOOK_EVENTS
    if not path.is_file():
        return [], 0
    events: list[dict[str, Any]] = []
    malformed = 0
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        try:
            event = json.loads(line)
        except ValueError:
            malformed += 1
            continue
        if isinstance(event, dict) and event.get("decision") == "deny":
            rule = event.get("rule_id") or "unknown"
            reason = event.get("reason")
            events.append(_event("hook_denial", f"hook-denial:{rule}", reason, HOOK_EVENTS))
    return events, malformed


def _run_events(repo: Path) -> tuple[list[dict[str, Any]], dict[str, int]]:
    """Cost/token evidence per run, plus the aggregate the report carries."""
    events: list[dict[str, Any]] = []
    totals = {"runs": 0, "tokens_input": 0, "tokens_output": 0}
    totals.update(cost_cents=0, over_budget_runs=0)
    for run_dir in sorted(p for p in (repo / RUNS_DIR).glob("*") if p.is_dir()):
        verdict = _read(run_dir / "verdict.json")
        if not isinstance(verdict, dict):
            continue
        metrics = verdict.get("metrics") if isinstance(verdict.get("metrics"), dict) else {}
        cost = _int(metrics.get("cost_cents"))
        totals["runs"] += 1
        totals["tokens_input"] += _int(metrics.get("tokens_input"))
        totals["tokens_output"] += _int(metrics.get("tokens_output"))
        totals["cost_cents"] += cost
        meta = _read(run_dir / "meta.json")
        budget = _int(meta.get("budget_cents")) if isinstance(meta, dict) else 0
        if 0 < budget < cost:
            totals["over_budget_runs"] += 1
            detail = f"cost_cents={cost} budget_cents={budget}"
            ref = str(run_dir.relative_to(repo))
            events.append(_event("cost", "cost:over-budget", detail, ref))
    return events, totals


def collect(repo: Path) -> tuple[list[dict[str, Any]], dict[str, int], int]:
    """Read every artifact family once; return evidence, cost totals and malformed count."""
    repo = Path(repo)
    events, malformed = _json_events(repo)
    hooks, hook_malformed = _hook_events(repo)
    runs, totals = _run_events(repo)
    return events + hooks + runs, totals, malformed + hook_malformed


def classify(mechanism: str) -> str:
    """Classify one recurring mechanism; rule families with no matching prefix stay unclear."""
    if mechanism in EXPLICIT:
        return EXPLICIT[mechanism]
    if mechanism.startswith("review:"):
        return PROJECT
    bare = mechanism.split(":", 1)[-1]
    if CORE_RULES.match(bare):
        return CORE
    if PROJECT_RULES.match(bare):
        return PROJECT
    return UNCLEAR


def group(evidence: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Group evidence by mechanism, then classify each group and cite its artifact refs."""
    buckets: dict[str, list[dict[str, Any]]] = {}
    for item in evidence:
        buckets.setdefault(item["mechanism"], []).append(item)
    findings = []
    for mechanism in sorted(buckets):
        items = buckets[mechanism]
        category = classify(mechanism)
        findings.append(
            {
                "mechanism": mechanism,
                "source": items[0]["source"],
                "category": category,
                "rationale": RATIONALE[category],
                "occurrences": len(items),
                "evidence": sorted({item["ref"] for item in items}),
            }
        )
    return findings


def build_report(repo: Path) -> dict[str, Any]:
    """Build the report; unclear findings land in ``unclassified`` and are never changed."""
    evidence, costs, malformed = collect(repo)
    findings = group(evidence)
    sources = {name: sum(1 for item in evidence if item["source"] == name) for name in SOURCES}
    return {
        "schema_version": SCHEMA_VERSION,
        "repo": str(repo),
        "action": "report_only",
        "sources": sources,
        "malformed": malformed,
        "cost": costs,
        "findings": [f for f in findings if f["category"] != UNCLEAR],
        "unclassified": [f for f in findings if f["category"] == UNCLEAR],
    }


def write_report(repo: Path, report: dict[str, Any]) -> Path:
    """Write the report atomically and only under ``.storage/orchestrator/``."""
    target = Path(repo) / REPORT_REL
    target.parent.mkdir(parents=True, exist_ok=True)
    temporary = target.with_name(target.name + ".tmp")
    temporary.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    temporary.replace(target)
    return target


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="SPEC-H60 per-project evidence collection")
    parser.add_argument("--repo", type=Path, default=Path("."))
    parser.add_argument("--once", action="store_true", help="one pass; never a daemon")
    args = parser.parse_args(argv)
    if not args.once:
        parser.error("evolution takes --once; it never runs as a daemon")
    report = build_report(args.repo)
    path = write_report(args.repo, report)
    print(
        f"project-evolution: findings={len(report['findings'])} "
        f"unclassified={len(report['unclassified'])} report={path}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
