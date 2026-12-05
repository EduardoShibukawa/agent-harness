"""Guardrails puros de review e overlay de decisão (MVP2_SPEC.md §3/§7). Sem I/O.

A precedência do MVP-1 é preservada: o overlay só altera decisões `PASS`/`FIX`;
um `STOP`/`ESCALATE` determinístico (dry_run, blocked, scope, limites) permanece.
Nunca há auto-merge: um `BLOCK` honorável vira `ESCALATE`/`CRITICAL_FINDING`.
"""

from __future__ import annotations

from collections.abc import Sequence
from typing import Any

from .decision import Decision

REVIEWERS = ("correctness", "security", "simplicity", "edge_cases")
VERDICTS = ("CLEAN", "CONCERN", "BLOCK", "ERROR")
SEVERITIES = ("low", "medium", "high", "critical")


def _error(reviewer: str, reason: str) -> dict[str, Any]:
    """Review inválido vira ERROR — nunca bloqueia nem aprova (fail-closed, §7)."""
    return {
        "schema_version": 1,
        "reviewer": reviewer,
        "verdict": "ERROR",
        "severity": "low",
        "findings": [],
        "summary": f"review inválido ({reason}); ignorado para decisão",
    }


def normalize_review(raw: Any, expected_reviewer: str) -> dict[str, Any]:
    """Normaliza/valida um review do adapter; anything inválido vira ERROR."""
    if not isinstance(raw, dict):
        return _error(expected_reviewer, "payload não é mapeamento")
    reviewer = raw.get("reviewer")
    if reviewer != expected_reviewer or reviewer not in REVIEWERS:
        return _error(expected_reviewer, f"reviewer inválido: {reviewer!r}")
    if raw.get("verdict") not in VERDICTS:
        return _error(expected_reviewer, f"verdict inválido: {raw.get('verdict')!r}")
    if raw.get("severity") not in SEVERITIES:
        return _error(expected_reviewer, f"severity inválida: {raw.get('severity')!r}")
    if not isinstance(raw.get("findings"), list):
        return _error(expected_reviewer, "findings deve ser lista")
    summary = raw.get("summary")
    if not isinstance(summary, str) or not summary.strip():
        return _error(expected_reviewer, "summary obrigatório")
    return {
        "schema_version": 1,
        "reviewer": reviewer,
        "verdict": raw["verdict"],
        "severity": raw["severity"],
        "findings": raw["findings"],
        "summary": summary,
    }


def honorable_block(review: dict[str, Any]) -> bool:
    """BLOCK só é honorável com finding critical + reason_code + evidence (§7.1)."""
    if review.get("verdict") != "BLOCK":
        return False
    for finding in review.get("findings", []):
        if not isinstance(finding, dict):
            continue
        if (
            finding.get("severity") == "critical"
            and str(finding.get("reason_code") or "").strip()
            and str(finding.get("evidence") or "").strip()
        ):
            return True
    return False


def _first_critical_code(review: dict[str, Any]) -> str:
    for finding in review.get("findings", []):
        if isinstance(finding, dict) and finding.get("severity") == "critical":
            return str(finding.get("reason_code") or "UNSPECIFIED")
    return "UNSPECIFIED"


def review_meta(reviews: Sequence[dict[str, Any]], reviewers: Sequence[str]) -> dict[str, Any]:
    """Bloco `review` para decision.json/summary.md (auditoria dos guardrails)."""
    blocks = [r for r in reviews if honorable_block(r)]
    unfounded = [
        r["reviewer"] for r in reviews if r.get("verdict") == "BLOCK" and not honorable_block(r)
    ]
    errors = [r["reviewer"] for r in reviews if r.get("verdict") == "ERROR"]
    concerns = sum(
        1 for r in reviews if r.get("verdict") == "CONCERN" or r["reviewer"] in unfounded
    )
    return {
        "reviewers": list(reviewers),
        "blocked_by": [
            {"reviewer": r["reviewer"], "reason_code": _first_critical_code(r)} for r in blocks
        ],
        "concerns": concerns,
        "errors": errors,
        "ignored_blocks": unfounded,
    }


def apply_reviews(
    base: Decision, reviews: Sequence[dict[str, Any]], reviewers: Sequence[str]
) -> tuple[Decision, dict[str, Any]]:
    """Aplica guardrails: retorna (decisão final, bloco review). Não muta a entrada.

    Só um BLOCK honorável altera PASS/FIX → ESCALATE/CRITICAL_FINDING. Determinístico
    (dry_run, blocked, scope_violation, limites) tem prioridade e permanece intacto.
    """
    meta = review_meta(reviews, reviewers)
    if meta["blocked_by"] and base.outcome in ("PASS", "FIX"):
        return Decision("ESCALATE", "CRITICAL_FINDING", True), meta
    return base, meta


def review_feedback(reviews: Sequence[dict[str, Any]]) -> list[str]:
    """Linhas estruturadas (reviewer/severity/reason_code + evidence) para o fix."""
    lines: list[str] = []
    for review in reviews:
        if review.get("verdict") not in ("CONCERN", "BLOCK"):
            continue
        for finding in review.get("findings", []):
            if not isinstance(finding, dict):
                continue
            code = str(finding.get("reason_code") or "UNSPECIFIED")
            evidence = str(finding.get("evidence") or "").strip()
            message = str(finding.get("message") or "").strip()
            lines.append(
                f"[{review['reviewer']}/{finding.get('severity', 'low')}/{code}] "
                f"{message} — evidência: {evidence}"
            )
    return lines
