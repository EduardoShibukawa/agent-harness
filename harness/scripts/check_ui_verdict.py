"""Fail-closed gate on hkit's machine-readable ``verify --ui`` report.

``hkit verify --layer ui`` runs the real UI verifier (L0/L1 structure, L2 pixel
diff, L3 vision judge) and writes a ``verify/2`` report to
``.storage/verify/runs/cli-ui.json``.  The CLI's own exit code is the first gate
(the Make target runs it without ``|| true``); this checker is a second,
fail-closed assertion on the UI layer's machine-readable report so a stale or
missing report can never silently pass.

It passes only when the report is present, is a fresh ``ui``/``verify/2`` report
for the expected HEAD, has verdict ``PASS`` and contains no error-severity
findings.  Any L0/L1 ``HG-UI-*`` error (or a live L3 judge rejection) sets verdict
``FAIL`` and is therefore a hard failure here.  In deterministic mode the judge
is ``SKIPPED_OFFLINE`` and never rejects.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any


def check(report: dict[str, Any], expect_sha: str | None = None) -> list[str]:
    """Return a list of problems; empty means the UI layer passed."""
    problems: list[str] = []
    if report.get("layer") != "ui":
        problems.append(f"layer={report.get('layer')!r} (expected 'ui')")
    version = str(report.get("schema_version") or "")
    if not version.startswith("verify/"):
        problems.append(f"schema_version={version!r} (expected verify/*)")
    if expect_sha and report.get("git_sha") != expect_sha:
        problems.append(f"git_sha={report.get('git_sha')!r} (expected {expect_sha!r}; stale report)")
    if report.get("verdict") != "PASS":
        problems.append(f"verdict={report.get('verdict')!r} (expected 'PASS')")
    errors = [f for f in report.get("findings") or [] if isinstance(f, dict) and f.get("severity") == "error"]
    if errors:
        ids = ", ".join(str(f.get("rule_id") or f.get("id") or "?") for f in errors)
        problems.append(f"{len(errors)} error finding(s): {ids}")
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Fail-closed gate on an hkit verify/2 UI report.")
    parser.add_argument("--report", type=Path, required=True, help="hkit cli-ui.json report")
    parser.add_argument("--expect-sha", default=None, help="HEAD sha the report must be for (staleness guard)")
    args = parser.parse_args(argv)

    try:
        report = json.loads(args.report.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        print(f"UI GATE FAIL: cannot read {args.report}: {exc}", file=sys.stderr)
        return 1
    if not isinstance(report, dict):
        print(f"UI GATE FAIL: {args.report} is not a JSON object", file=sys.stderr)
        return 1

    problems = check(report, args.expect_sha)
    if problems:
        print(f"UI GATE FAIL: {'; '.join(problems)}", file=sys.stderr)
        return 1
    print(f"UI GATE PASS: {report.get('summary') or report.get('run_id')}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
