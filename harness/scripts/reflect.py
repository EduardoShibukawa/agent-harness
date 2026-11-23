#!/usr/bin/env python3
"""Feedback ledger and reflection pass skill (`GOV-003 §4`, `GOV-004 §3.1`).

Subcommands:
  mine    Inspect git commit history and local Orca/OpenCode sessions for candidate findings.
  record  Append a validated finding to harness/governance/feedback_ledger.jsonl.
  check   Validate ledger schema, verify `enforced_by` targets exist, and enforce the N >= 3 hotspot gate.
  dream   Aggregate the whole corpus by (module, root_cause_class) and recommend refactors vs. lint rules.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sqlite3
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_LEDGER = ROOT / "harness" / "governance" / "feedback_ledger.jsonl"

VALID_FIX_TYPES = frozenset({"point_fix", "regex_patch", "property_test", "lint_rule", "arch_refactor"})
PATCH_FIX_TYPES = frozenset({"point_fix", "regex_patch"})
RESOLUTION_FIX_TYPES = frozenset({"arch_refactor", "lint_rule"})
REQUIRED_FIELDS = ("id", "session", "module", "root_cause_class", "fix_type", "enforced_by", "summary")

# Hotspots explicitly scheduled for structural replacement in GOV-003 §6.4 / GOV-004 §5 Step 3.
# ADR-007 (parse-once routing Frame + decision table) is complete, so there are zero permanent
# exemptions: every remaining hotspot must fail the gate until it is refactored.
SCHEDULED_GOV003_REFACTORS: dict[tuple[str, str], str] = {}


def load_ledger(path: Path = DEFAULT_LEDGER) -> list[dict[str, Any]]:
    if not path.exists():
        raise FileNotFoundError(f"Feedback ledger not found: {path}")
    entries: list[dict[str, Any]] = []
    for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.strip()
        if not line:
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError as exc:
            raise ValueError(f"{path}:{lineno}: invalid JSON: {exc}") from exc
        if not isinstance(obj, dict):
            raise ValueError(f"{path}:{lineno}: expected JSON object, got {type(obj).__name__}")
        obj["_lineno"] = lineno
        entries.append(obj)
    return entries


def _enforced_by_exists(target: str) -> bool:
    """Verify that the file (and optional ::symbol) referenced by `enforced_by` exists in the repo."""
    file_part, _, symbol = target.partition("::")
    path = ROOT / file_part.strip()
    if not path.exists():
        return False
    if symbol and path.is_file():
        content = path.read_text(encoding="utf-8", errors="replace")
        return symbol.strip() in content
    return True


def analyze_ledger(entries: list[dict[str, Any]]) -> dict[str, Any]:
    """Validate schema, check enforced_by existence, and compute hotspot streaks."""
    schema_errors: list[str] = []
    seen_ids: set[str] = set()

    # Track un-resolved patch streaks per (module, root_cause_class)
    active_streaks: dict[tuple[str, str], list[str]] = defaultdict(list)
    total_counts: dict[tuple[str, str], Counter[str]] = defaultdict(Counter)
    class_modules: dict[str, set[str]] = defaultdict(set)

    for entry in entries:
        lineno = entry.get("_lineno", "?")
        missing = [f for f in REQUIRED_FIELDS if not str(entry.get(f) or "").strip()]
        if missing:
            schema_errors.append(f"line {lineno}: missing required fields: {', '.join(missing)}")
            continue

        eid = str(entry["id"]).strip()
        if eid in seen_ids:
            schema_errors.append(f"line {lineno}: duplicate id '{eid}'")
        seen_ids.add(eid)

        fix_type = str(entry["fix_type"]).strip()
        if fix_type not in VALID_FIX_TYPES:
            schema_errors.append(
                f"line {lineno} ({eid}): invalid fix_type '{fix_type}' (expected one of {sorted(VALID_FIX_TYPES)})"
            )

        enforced_by = str(entry["enforced_by"]).strip()
        if not _enforced_by_exists(enforced_by):
            schema_errors.append(f"line {lineno} ({eid}): enforced_by target does not exist: '{enforced_by}'")

        key = (str(entry["module"]).strip(), str(entry["root_cause_class"]).strip())
        total_counts[key][fix_type] += 1
        class_modules[key[1]].add(key[0])

        if fix_type in PATCH_FIX_TYPES:
            active_streaks[key].append(eid)
        elif fix_type in RESOLUTION_FIX_TYPES or fix_type == "property_test":
            # A subsequent arch_refactor, lint_rule, or property_test resets the un-refactored patch streak
            active_streaks[key] = []

    hotspots: list[dict[str, Any]] = []
    for (module, rclass), ids in sorted(active_streaks.items()):
        if len(ids) >= 3:
            scheduled = SCHEDULED_GOV003_REFACTORS.get((module, rclass))
            hotspots.append(
                {
                    "module": module,
                    "root_cause_class": rclass,
                    "patch_count": len(ids),
                    "patch_ids": list(ids),
                    "scheduled_refactor": scheduled,
                }
            )

    cross_module = {rclass: sorted(mods) for rclass, mods in sorted(class_modules.items()) if len(mods) >= 2}

    return {
        "entry_count": len(entries),
        "schema_errors": schema_errors,
        "hotspots": hotspots,
        "total_counts": total_counts,
        "cross_module": cross_module,
    }


def cmd_check(args: argparse.Namespace) -> int:
    ledger_path = Path(args.ledger)
    try:
        entries = load_ledger(ledger_path)
    except (FileNotFoundError, ValueError) as exc:
        print(f"reflect check: FAIL — {exc}", file=sys.stderr)
        return 1

    if not entries:
        print("reflect check: FAIL — feedback_ledger.jsonl is empty", file=sys.stderr)
        return 1

    report = analyze_ledger(entries)
    if report["schema_errors"]:
        for err in report["schema_errors"]:
            print(f"reflect check: SCHEMA ERROR — {err}", file=sys.stderr)
        return 1

    unscheduled_hotspots = [h for h in report["hotspots"] if not h["scheduled_refactor"]]
    scheduled_hotspots = [h for h in report["hotspots"] if h["scheduled_refactor"]]

    for h in report["hotspots"]:
        status = f" [SCHEDULED: {h['scheduled_refactor']}]" if h["scheduled_refactor"] else " [UNRESOLVED]"
        msg = (
            f"Hotspot detected: {h['module']} has {h['patch_count']} point-fixes/regex-patches "
            f"({', '.join(h['patch_ids'])}) for {h['root_cause_class']} — "
            f"refactor the abstraction, do not add another patch.{status}"
        )
        stream = sys.stdout if (args.report_only or (h["scheduled_refactor"] and not args.strict)) else sys.stderr
        print(msg, file=stream)

    if args.strict and report["hotspots"] and not args.report_only:
        return 1
    if unscheduled_hotspots and not args.report_only:
        return 1

    # Visible diagnostic note: a root-cause class that recurs across >= 2 modules is a
    # candidate for a lint rule or an architectural boundary. It is a warning, never a
    # gate, so the existing ledger still passes `check --strict`.
    for rclass, mods in report["cross_module"].items():
        resolutions = sum(
            report["total_counts"][(module, rclass)]["lint_rule"]
            + report["total_counts"][(module, rclass)]["arch_refactor"]
            for module in mods
        )
        if resolutions == 0:
            print(
                f"reflect check: note — cross-module recurrence of '{rclass}' across "
                f"{len(mods)} modules without a lint_rule or arch_refactor: {', '.join(mods)}"
            )

    print(
        f"reflect check: OK ({report['entry_count']} entries validated, "
        f"{len(scheduled_hotspots)} scheduled hotspot(s), {len(unscheduled_hotspots)} unresolved hotspot(s))"
    )
    return 0


def cmd_record(args: argparse.Namespace) -> int:
    ledger_path = Path(args.ledger)
    entries = load_ledger(ledger_path) if ledger_path.exists() else []
    if any(str(e.get("id")).strip() == args.id.strip() for e in entries):
        print(f"reflect record: FAIL — id '{args.id}' already exists in {ledger_path}", file=sys.stderr)
        return 1
    if args.fix_type not in VALID_FIX_TYPES:
        print(f"reflect record: FAIL — invalid fix_type '{args.fix_type}'", file=sys.stderr)
        return 1
    if not _enforced_by_exists(args.enforced_by):
        print(f"reflect record: FAIL — enforced_by target '{args.enforced_by}' does not exist", file=sys.stderr)
        return 1

    record = {
        "id": args.id.strip(),
        "session": args.session.strip(),
        "module": args.module.strip(),
        "root_cause_class": args.root_cause.strip(),
        "fix_type": args.fix_type.strip(),
        "enforced_by": args.enforced_by.strip(),
        "summary": args.summary.strip(),
    }
    ledger_path.parent.mkdir(parents=True, exist_ok=True)
    with ledger_path.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps(record, ensure_ascii=False) + "\n")
    print(f"reflect record: recorded {record['id']} -> {ledger_path.relative_to(ROOT)}")
    return 0


def cmd_dream(args: argparse.Namespace) -> int:
    ledger_path = Path(args.ledger)
    entries = load_ledger(ledger_path)
    report = analyze_ledger(entries)

    print("=== Reflection Pass ('Dream') — Corpus Aggregation ===")
    print(f"Total recorded findings: {report['entry_count']}")
    print("\n1. Top Hotspots by (module, root_cause_class):")
    ranked = sorted(
        report["total_counts"].items(),
        key=lambda kv: (kv[1]["point_fix"] + kv[1]["regex_patch"], sum(kv[1].values())),
        reverse=True,
    )
    for (module, rclass), counts in ranked:
        patches = counts["point_fix"] + counts["regex_patch"]
        resolutions = counts["arch_refactor"] + counts["lint_rule"] + counts["property_test"]
        total = sum(counts.values())
        action = (
            "ACTION: Architecture Refactor required (N >= 3 patches)"
            if patches >= 3 and resolutions == 0
            else ("RESOLVED by refactor/property/lint" if resolutions > 0 else "Monitor")
        )
        print(
            f"  - {module} :: {rclass} -> total={total} "
            f"(patches={patches}, refactors/rules/props={resolutions}) [{action}]"
        )

    print("\n2. Cross-Module Root-Cause Classes (candidates for lint rules / type boundaries):")
    for rclass, mods in report["cross_module"].items():
        print(f"  - {rclass} ({len(mods)} modules): {', '.join(mods)}")

    return 0


def cmd_mine(args: argparse.Namespace) -> int:
    ledger_path = Path(args.ledger)
    known_ids = {str(e.get("id")) for e in (load_ledger(ledger_path) if ledger_path.exists() else [])}

    proc = subprocess.run(
        ["git", "log", "--oneline", "-n", str(args.limit)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    marker_re = re.compile(r"\b((?:ARCH|UX|CORRECTNESS|JUDGE-A|JUDGE-B|SYN|docs|D)-\d+)\b")
    candidates: list[dict[str, str]] = []
    for line in proc.stdout.splitlines():
        sha, _, subject = line.partition(" ")
        for match in marker_re.finditer(subject):
            fid = match.group(1)
            if fid not in known_ids:
                candidates.append({"id": fid, "commit": sha, "subject": subject})

    opencode_sessions = 0
    db_path = Path(os.path.expanduser("~/.local/share/opencode/opencode.db"))
    if db_path.exists():
        try:
            conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
            row = conn.execute("SELECT count(*) FROM session_v2 WHERE directory LIKE '%alti%'").fetchone()
            opencode_sessions = int(row[0]) if row else 0
            conn.close()
        except sqlite3.Error:
            pass

    print(
        f"reflect mine: scanned {len(proc.stdout.splitlines())} git commits and {opencode_sessions} OpenCode session(s); "
        f"{len(known_ids)} already in ledger, {len(candidates)} unrecorded commit marker(s)."
    )
    for item in candidates[:20]:
        print(f"  candidate: {item['id']} ({item['commit']}) — {item['subject']}")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="reflect.py",
        description="Mine, record, check, and aggregate the autonomous SDLC feedback ledger (GOV-003 / GOV-004).",
    )
    parser.add_argument(
        "--ledger",
        default=str(DEFAULT_LEDGER),
        help="Path to feedback_ledger.jsonl (default: harness/governance/feedback_ledger.jsonl)",
    )
    sub = parser.add_subparsers(dest="subcommand", required=True)

    p_mine = sub.add_parser("mine", help="Mine git log and local Orca/OpenCode sessions for candidate findings.")
    p_mine.add_argument("--limit", type=int, default=150, help="Max git commits to scan (default: 150).")
    p_mine.set_defaults(func=cmd_mine)

    p_rec = sub.add_parser("record", help="Append a validated finding to feedback_ledger.jsonl.")
    p_rec.add_argument("--id", required=True, help="Unique finding identifier (e.g. ARCH-45).")
    p_rec.add_argument("--session", default="local", help="Session or commit origin.")
    p_rec.add_argument("--module", required=True, help="Repository-relative module path.")
    p_rec.add_argument("--root-cause", required=True, help="Canonical root_cause_class.")
    p_rec.add_argument("--fix-type", required=True, choices=sorted(VALID_FIX_TYPES), help="Fix classification.")
    p_rec.add_argument("--enforced-by", required=True, help="Test file or lint rule enforcing the fix.")
    p_rec.add_argument("--summary", required=True, help="One-line summary of the finding and resolution.")
    p_rec.set_defaults(func=cmd_record)

    p_chk = sub.add_parser("check", help="Validate schema, enforced_by existence, and the N >= 3 hotspot rule.")
    p_chk.add_argument(
        "--report-only",
        action="store_true",
        help="Print hotspot diagnostics without returning a non-zero exit code on hotspots.",
    )
    p_chk.add_argument(
        "--strict",
        action="store_true",
        help="Fail even on hotspots already scheduled for refactoring in GOV-003 §6.4.",
    )
    p_chk.set_defaults(func=cmd_check)

    p_drm = sub.add_parser("dream", help="Aggregate corpus trends by (module, root_cause_class).")
    p_drm.set_defaults(func=cmd_dream)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
