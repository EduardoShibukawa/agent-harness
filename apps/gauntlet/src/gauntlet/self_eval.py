"""Autoavaliação determinística por rodada/loop. Sem I/O."""

from __future__ import annotations

from typing import Any

SEVERITY_ORDER = ("low", "medium", "high", "critical")


def _recommendation(outcome: str, risk_signals: list[str], checks_passed: bool) -> str:
    if outcome == "PASS":
        return "STOP"
    if outcome == "ESCALATE":
        if "scope_violation" in risk_signals or "critical_findings" in risk_signals:
            return "ESCALATE"
        return "RETRY_DIFFERENT_MODE"
    if outcome == "FIX":
        if checks_passed and "critical_findings" in risk_signals:
            return "ESCALATE"
        return "FIX"
    if outcome == "STOP":
        return "STOP"
    return "CONTINUE"


def evaluate(
    *,
    run_id: str,
    round_number: int,
    verify: dict[str, Any],
    decision: dict[str, Any],
    reviews: list[dict[str, Any]] | None = None,
    spent_usd: float = 0.0,
    mode: str | None = None,
    memory_mode_stats: dict[str, Any] | None = None,
    memory_recent_reasons: list[str] | None = None,
    flaky_checks: list[dict[str, Any]] | None = None,
) -> dict[str, Any]:
    checks = verify.get("checks", []) if isinstance(verify, dict) else []
    total_checks = len(checks)
    passed_checks = sum(1 for c in checks if c.get("passed"))
    pass_rate = (passed_checks / total_checks) if total_checks else 0.0

    findings_by_severity = {s: 0 for s in SEVERITY_ORDER}
    review_errors = 0
    honorable_blocks = 0
    for review in reviews or []:
        if not isinstance(review, dict):
            continue
        if review.get("verdict") == "ERROR":
            review_errors += 1
        for finding in review.get("findings", []):
            if not isinstance(finding, dict):
                continue
            sev = str(finding.get("severity") or "low")
            if sev in findings_by_severity:
                findings_by_severity[sev] += 1
            if (
                finding.get("severity") == "critical"
                and str(finding.get("reason_code") or "").strip()
                and str(finding.get("evidence") or "").strip()
            ):
                honorable_blocks += 1

    scope = decision.get("scope") or {}
    scope_clean = not bool(scope.get("violation"))
    outcome = str(decision.get("outcome") or "")
    reason_code = str(decision.get("reason_code") or "")
    terminal = bool(decision.get("terminal"))

    risk_signals: list[str] = []
    if not verify.get("passed", False):
        risk_signals.append("checks_failed")
    if not scope_clean:
        risk_signals.append("scope_violation")
    if findings_by_severity["critical"] > 0:
        risk_signals.append("critical_findings")
    if review_errors:
        risk_signals.append("review_errors")
    if outcome in {"ESCALATE", "STOP"}:
        risk_signals.append("terminal_non_pass")
    if spent_usd <= 0:
        risk_signals.append("cost_unknown")
    flaky_checks = list(flaky_checks or [])
    if flaky_checks:
        risk_signals.append("flaky_checks")

    # Simple deterministic score 0..100; not a quality guarantee.
    score = 100.0
    score -= (1.0 - pass_rate) * 50.0
    score -= min(findings_by_severity["critical"], 5) * 15.0
    score -= min(findings_by_severity["high"], 5) * 5.0
    score -= min(findings_by_severity["medium"], 5) * 2.0
    if not scope_clean:
        score -= 20.0
    if outcome != "PASS":
        score -= 10.0
    if flaky_checks:
        score -= min(len(flaky_checks), 5) * 5.0
    score = max(0.0, min(100.0, round(score, 2)))

    recommendation = _recommendation(outcome, risk_signals, bool(verify.get("passed", False)))
    notes: list[str] = []
    if outcome == "PASS":
        notes.append("checks verdes e sem bloqueio crítico")
    elif outcome == "FIX":
        notes.append("aplicar feedback determinístico/review na próxima rodada")
    elif outcome == "ESCALATE":
        notes.append("requer decisão humana; sem auto-merge")
    elif outcome == "STOP":
        notes.append("parada explícita por limite/bloqueio")
    if flaky_checks:
        names = ", ".join(f.get("name", "?") for f in flaky_checks[:5])
        notes.append(f"cautela: flakiness detectada em checks [{names}]")
        if recommendation == "STOP":
            recommendation = "CONTINUE"

    memory_comparison: dict[str, Any] | None = None
    if memory_mode_stats and mode:
        stats = memory_mode_stats.get(mode) if isinstance(memory_mode_stats, dict) else None
        if isinstance(stats, dict) and stats.get("total"):
            avg = float(stats.get("pass_rate", 0.0))
            current = 1.0 if outcome == "PASS" else 0.0
            delta = round(current - avg, 4)
            memory_comparison = {
                "mode": mode,
                "mode_pass_rate": avg,
                "delta_vs_mode": delta,
                "above_mode_average": delta >= 0,
                "samples": stats.get("total", 0),
            }
            if delta < 0:
                notes.append(f"abaixo da média histórica do modo {mode}")
            else:
                notes.append(f"no/above média histórica do modo {mode}")

    recent_reasons = list(memory_recent_reasons or [])[-5:]
    if recent_reasons:
        # heuristic: if same reason repeated >=2 in recent history, suggest mode change
        from collections import Counter

        counts = Counter(recent_reasons)
        top_reason, top_count = counts.most_common(1)[0]
        if top_count >= 2 and outcome != "PASS":
            notes.append(f"histórico recente: '{top_reason}' repetido {top_count}x")
            if recommendation == "FIX" and top_reason in {
                "SCOPE_VIOLATION",
                "LANE_OWNERSHIP_VIOLATION",
            }:
                recommendation = "ESCALATE"

    stability = {
        "flaky_checks": flaky_checks,
        "flaky_count": len(flaky_checks),
        "stable": len(flaky_checks) == 0,
    }
    if memory_comparison is not None:
        memory_comparison = {
            **memory_comparison,
            "recent_reasons": recent_reasons,
            "flaky_count": len(flaky_checks),
        }

    return {
        "schema_version": 1,
        "run_id": run_id,
        "round": round_number,
        "outcome": outcome,
        "reason_code": reason_code,
        "terminal": terminal,
        "converged": outcome == "PASS",
        "checks": {
            "total": total_checks,
            "passed": passed_checks,
            "failed": total_checks - passed_checks,
            "pass_rate": round(pass_rate, 4),
        },
        "findings": {
            "by_severity": findings_by_severity,
            "total": sum(findings_by_severity.values()),
            "honorable_blocks": honorable_blocks,
            "review_errors": review_errors,
        },
        "scope": {"clean": scope_clean, "reason": scope.get("reason")},
        "cost": {"spent_usd": round(float(spent_usd), 6), "reported": spent_usd > 0},
        "policies": {
            "auto_merge": False,
            "sensitive_action_required": bool(
                (decision.get("policies") or {}).get("sensitive_action_required")
            )
            or outcome in {"ESCALATE", "STOP"},
        },
        "risk_signals": risk_signals,
        "score": score,
        "recommendation": recommendation,
        "notes": notes,
        "stability": stability,
        "memory_comparison": memory_comparison,
        "memory_recent_reasons": recent_reasons,
    }
