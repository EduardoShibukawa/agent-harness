"""Test double for the pluggable reviewer adapter interface (guardrail wiring only).

NOT the default adapter: the main flow uses `gauntlet.reviewers` (real deterministic
lenses). This fixture emits a contract-valid review chosen by `GAUNTLET_TEST_VERDICT`
so tests can exercise the loop's BLOCK/CONCERN wiring without inventing a diff.
Evidence is anchored to the real task text from the redacted review package.
"""

from __future__ import annotations

import json
import os
from pathlib import Path


def main() -> int:
    package = json.loads(Path(os.environ["GAUNTLET_REVIEW_INPUT"]).read_text(encoding="utf-8"))
    reviewer = os.environ.get("GAUNTLET_REVIEWER", "security")
    verdict = os.environ.get("GAUNTLET_TEST_VERDICT", "CLEAN")
    evidence = str(package.get("task") or "(sem tarefa)").splitlines()[0]

    if verdict == "BLOCK":
        findings = [
            {
                "severity": "critical",
                "reason_code": "HARDCODED_SECRET",
                "evidence": evidence,
                "message": "segredo crítico ancorado na tarefa",
            }
        ]
        summary = "bloqueio honorável de teste"
    elif verdict == "CONCERN":
        findings = [
            {
                "severity": "medium",
                "reason_code": "TEST_CONCERN",
                "evidence": evidence,
                "message": "ponto de atenção de teste",
            }
        ]
        summary = "concern de teste"
    else:
        findings = []
        summary = "sem achados"

    severity = "critical" if verdict == "BLOCK" else ("medium" if verdict == "CONCERN" else "low")
    print(
        json.dumps(
            {
                "schema_version": 1,
                "reviewer": reviewer,
                "verdict": verdict,
                "severity": severity,
                "findings": findings,
                "summary": summary,
            },
            ensure_ascii=False,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
