"""Núcleo puro de decisão do loop. Sem I/O (Sans-IO, CONVENTIONS #1)."""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass


@dataclass(frozen=True)
class Decision:
    outcome: str  # PASS | FIX | ESCALATE | STOP
    reason_code: str
    terminal: bool


# Ordem de prioridade: PASS > ESCALATE > STOP > FIX (MVP1_SPEC.md §7).
def decide(
    *,
    passed: bool,
    blocked: bool = False,
    critical_finding: bool = False,
    scope_violation: bool = False,
    rounds_used: int,
    max_rounds: int,
    elapsed_seconds: float,
    timeout_seconds: float,
    spent_usd: float,
    budget_usd: float,
    dry_run: bool = False,
) -> Decision:
    if dry_run:
        return Decision("STOP", "DRY_RUN", True)
    # Bloqueio/achado crítico é ESCALATE (não é limite). Escopo fora do allowlist
    # é condição de intervenção humana: ESCALATE com reason_code próprio.
    if blocked:
        return Decision("ESCALATE", "BLOCKED", True)
    if critical_finding:
        return Decision("ESCALATE", "CRITICAL_FINDING", True)
    if scope_violation:
        return Decision("ESCALATE", "SCOPE_VIOLATION", True)
    if passed:
        return Decision("PASS", "CHECKS_GREEN", True)
    if rounds_used >= max_rounds or elapsed_seconds >= timeout_seconds or spent_usd >= budget_usd:
        if rounds_used >= max_rounds:
            code = "MAX_ROUNDS"
        elif elapsed_seconds >= timeout_seconds:
            code = "TIMEOUT"
        else:
            code = "BUDGET"
        return Decision("STOP", code, True)
    return Decision("FIX", "CHECKS_FAILED", False)


def from_verify(
    verify: Mapping[str, object],
    *,
    rounds_used: int,
    limits: Mapping[str, object],
) -> Decision:
    """Conveniência: extrai campos de um verify.json + limits do config."""
    return decide(
        passed=bool(verify.get("passed", False)),
        blocked=bool(verify.get("blocked", False)),
        critical_finding=bool(verify.get("critical_finding", False)),
        scope_violation=bool(verify.get("scope_violation", False)),
        rounds_used=rounds_used,
        max_rounds=int(limits["max_rounds"]),
        elapsed_seconds=float(limits.get("elapsed_seconds", 0)),
        timeout_seconds=float(limits["timeout_seconds"]),
        spent_usd=float(limits.get("spent_usd", 0)),
        budget_usd=float(limits["budget_usd"]),
        dry_run=bool(verify.get("dry_run", False)),
    )
