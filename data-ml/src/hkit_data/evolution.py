"""SPEC-H60 T01/T02/T03 — read existing ``.storage/`` artifacts, group recurring problems
by mechanism, classify each as project craft, core defect or unclear, turn project
findings into gated change proposals (shadow/A-B, approval, rollback, safety floor) and
core findings into redacted, deduplicated issue drafts that are never created without
owner opt-in and approval. Writes only ``.storage/orchestrator/evolution_report.json``;
unclear findings are never auto-changed and no proposal weakens the harness floor.
"""

from __future__ import annotations

import argparse
import json
import re
from collections.abc import Iterable
from fnmatch import fnmatch
from pathlib import Path, PurePosixPath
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

# T02 — a project proposal is a readable diff plus a shadow/A-B, approval and
# rollback record. The harness core, derived state and tests stay read-only, and
# the named harness fields are the safety-floor invariants craft may not weaken.
PROPOSAL_VERSION = "project-proposal/1"
PROPOSED, VALIDATED, REJECTED = "proposed", "validated", "rejected"
FLOOR_GLOBS = (
    "crates/**",
    "schemas/**",
    ".storage/**",
    "**/tests/**",
    "**/test_*.py",
    "**/conftest.py",
)
FLOOR_FIELDS = frozenset({"verify_rules", "post_checks", "slop_budget", "protected_paths"})


def _glob_match(parts: tuple[str, ...], patterns: list[str]) -> bool:
    """Segment-aware glob so ``**`` spans any depth (``pathlib.match`` does not)."""
    if not patterns:
        return not parts
    if patterns[0] == "**":
        return _glob_match(parts, patterns[1:]) or (
            bool(parts) and _glob_match(parts[1:], patterns)
        )
    return bool(parts) and fnmatch(parts[0], patterns[0]) and _glob_match(parts[1:], patterns[1:])


def _floor_path(path: str) -> bool:
    """True for the core/derived/test paths or absolute/escaping paths a proposal may not touch."""
    candidate = path.replace("\\", "/").strip()
    posix = PurePosixPath(candidate)
    if candidate.startswith("/") or ".." in posix.parts:
        return True
    return any(_glob_match(posix.parts, glob.split("/")) for glob in FLOOR_GLOBS)


def floor_violations(paths: Iterable[str], fields: Iterable[str] = ()) -> list[str]:
    """Reasons a proposal is refused: protected path or a safety-floor field."""
    reasons = [f"protected path: {path}" for path in paths if _floor_path(str(path))]
    reasons += [f"safety-floor field: {field}" for field in fields if field in FLOOR_FIELDS]
    return sorted(set(reasons))


def _rollback_note(paths: list[str]) -> str:
    targets = ", ".join(paths) if paths else "the changed files"
    return f"restore {targets} from the pre-rollout git snapshot"


def build_proposals(
    findings: Iterable[dict[str, Any]], changes: Iterable[dict[str, Any]] = ()
) -> list[dict[str, Any]]:
    """Structure one gated proposal per project finding that has a candidate change.

    ``changes`` is the loop's proposed craft edit: ``mechanism`` plus ``paths``,
    optional harness ``fields`` and a readable unified ``diff``. A change touching
    the floor is rejected outright; every other proposal starts ``proposed`` with
    shadow/A-B pending and owner approval pending.
    """
    by_mechanism = {str(change["mechanism"]): change for change in changes if "mechanism" in change}
    proposals = []
    for finding in findings:
        change = by_mechanism.get(finding["mechanism"])
        if finding["category"] != PROJECT or change is None:
            continue
        paths = sorted({str(path) for path in change.get("paths", ())})
        fields = sorted({str(field) for field in change.get("fields", ())})
        violations = floor_violations(paths, fields)
        diff, _ = redact_text(str(change.get("diff", "")))
        proposals.append(
            {
                "schema_version": PROPOSAL_VERSION,
                "mechanism": finding["mechanism"],
                "category": finding["category"],
                "occurrences": finding["occurrences"],
                "evidence": list(finding["evidence"]),
                "paths": paths,
                "diff": diff,
                "shadow": {"status": "pending", "baseline": None, "candidate": None},
                "approval": "pending",
                "rollback": _rollback_note(paths),
                "status": REJECTED if violations else PROPOSED,
                "reason": "; ".join(violations)
                if violations
                else "awaiting shadow/A-B and owner approval",
            }
        )
    return proposals


def shadow_evaluate(
    proposal: dict[str, Any], baseline: dict[str, Any], candidate: dict[str, Any]
) -> dict[str, Any]:
    """Record both A/B arms; a measured success-rate drop rejects the proposal.

    An arm with fewer than one run is unmeasured, so the proposal stays
    ``proposed``; a clean shadow run validates it but never grants approval.
    """
    decided = {**proposal, "shadow": dict(proposal["shadow"])}
    if proposal["status"] == REJECTED:
        return decided
    base_rate = baseline.get("success_rate")
    cand_rate = candidate.get("success_rate")
    measured = (
        isinstance(base_rate, (int, float))
        and isinstance(cand_rate, (int, float))
        and baseline.get("runs", 0) >= 1
        and candidate.get("runs", 0) >= 1
    )
    if not measured:
        decided["shadow"].update(status="pending", baseline=base_rate, candidate=cand_rate)
        return decided
    regressed = cand_rate < base_rate
    decided["shadow"].update(
        status="failed" if regressed else "passed", baseline=base_rate, candidate=cand_rate
    )
    if regressed:
        decided["status"] = REJECTED
        decided["reason"] = "success rate regressed vs baseline"
    elif decided["status"] == PROPOSED:
        decided["status"] = VALIDATED
        decided["reason"] = "shadow/A-B clean; awaiting owner approval"
    return decided


# T03 — a core finding becomes a redacted, deduplicated GitHub issue draft. hkit
# never edits code, opens a PR or calls GitHub itself: creation needs opt-in plus
# a named owner approval, and even then it only hands the argv to the owner.
ISSUE_VERSION = "core-issue/1"
DRAFTED, DUPLICATE, APPROVED = "draft", "duplicate", "approved"
KNOWN_ISSUES_REL = ".storage/orchestrator/known_issues.json"
ISSUE_LABELS = ("core-defect", "harness")
ISSUE_FOOTER = "Draft only: no code edit, no PR. Reported by hkit project evolution (SPEC-H60)."


def _issue_key(mechanism: str) -> str:
    """Dedupe identity of a mechanism: its rule name without the source prefix."""
    return _squash(mechanism.split(":", 1)[-1])


def _squash(text: str) -> str:
    """Lowercase words separated by one space, so titles compare regardless of punctuation."""
    return " ".join(re.sub(r"[^a-z0-9]+", " ", text.lower()).split())


def _issue_body(finding: dict[str, Any], key: str) -> tuple[str, int]:
    """Expected/actual plus cited evidence, redacted before any human or API sees it."""
    lines = [
        f"Core defect candidate: {finding['mechanism']}",
        "",
        f"Expected: the harness refuses or reports {key} through its fixed safety floor.",
        f"Actual: the same mechanism recurred {finding['occurrences']} time(s) in this project.",
    ]
    detail = str(finding.get("detail") or "").strip()
    if detail:
        lines += ["", f"Detail: {detail[:DETAIL_LIMIT]}"]
    lines += ["", "Evidence:", *(f"- {ref}" for ref in finding["evidence"]), "", ISSUE_FOOTER]
    return redact_text("\n".join(lines))


def known_issues(repo: Path) -> list[Any]:
    """Owner-maintained snapshot of open and closed issues used to dedupe drafts."""
    snapshot = _read(Path(repo) / KNOWN_ISSUES_REL)
    return snapshot if isinstance(snapshot, list) else []


def build_issue_drafts(
    findings: Iterable[dict[str, Any]], known: Iterable[Any] = ()
) -> list[dict[str, Any]]:
    """Draft one issue per core finding; a mechanism already reported is a duplicate.

    Project and unclear findings never become issues, and every draft stays a draft
    until :func:`approve_issue` sees opt-in and an owner approval.
    """
    known_keys = {
        _squash(str(item.get("title", "") if isinstance(item, dict) else item or ""))
        for item in known
    }
    drafts = []
    for finding in findings:
        if finding["category"] != CORE:
            continue
        key = _issue_key(finding["mechanism"])
        body, redactions = _issue_body(finding, key)
        duplicate = any(key and key in reported for reported in known_keys)
        drafts.append(
            {
                "schema_version": ISSUE_VERSION,
                "mechanism": finding["mechanism"],
                "title": f"[core] {finding['mechanism']} recurs in a project",
                "body": body,
                "labels": list(ISSUE_LABELS),
                "evidence": list(finding["evidence"]),
                "redactions": redactions,
                "approval": "pending",
                "command": None,
                "status": DUPLICATE if duplicate else DRAFTED,
                "reason": "already reported in " + KNOWN_ISSUES_REL
                if duplicate
                else "awaiting opt-in and owner approval",
            }
        )
    return drafts


def approve_issue(
    draft: dict[str, Any], *, opt_in: bool = False, approved_by: str | None = None
) -> dict[str, Any]:
    """Gate one draft behind opt-in plus a named approver; return argv, never run it."""
    decided = {**dict(draft), "approval": "pending", "command": None}
    if decided["status"] == DUPLICATE:
        decided["approval"] = "blocked: already reported"
    elif not opt_in:
        decided["approval"] = "blocked: issue creation is opt-in"
    elif not (approved_by or "").strip():
        decided["approval"] = "blocked: owner approval required"
    else:
        labels = [part for label in ISSUE_LABELS for part in ("--label", label)]
        decided["approval"] = f"approved by {approved_by.strip()}"
        decided["command"] = [
            "gh",
            "issue",
            "create",
            "--title",
            decided["title"],
            "--body",
            decided["body"],
            *labels,
        ]
        decided["status"] = APPROVED
    return decided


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
        "issue_drafts": build_issue_drafts(findings, known_issues(repo)),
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
        f"unclassified={len(report['unclassified'])} "
        f"issue_drafts={len(report['issue_drafts'])} report={path}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
