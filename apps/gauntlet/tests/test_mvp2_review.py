"""Testes dos guardrails de review (MVP2_SPEC.md §7) sobre reviewers reais.

Usa `src/gauntlet/review.py` (overlay puro) e saídas dos reviewers determinísticos
reais. Nenhum mock/cenário: os reviews vêm de `gauntlet.reviewers.review`.
"""

from __future__ import annotations

import pytest

from gauntlet.decision import Decision
from gauntlet.review import apply_reviews, honorable_block, normalize_review
from gauntlet.reviewers import review

PASS = Decision("PASS", "CHECKS_GREEN", True)


def _package(diff: str = "+x = 1", checks: list[dict] | None = None) -> dict:
    return {
        "task": "tarefa",
        "diff": "+++ b/sample.py\n" + diff + "\n",
        "verify": {"checks": checks or []},
    }


def _block() -> dict:
    """BLOCK honorável: segredo com token reconhecido (critical + evidence)."""
    return normalize_review(
        review("security", _package("+    api_key = 'ghp_abcdefghijklmnop1234'")),
        "security",
    )


def _concern() -> dict:
    """CONCERN real: check falhou (high, não bloqueia)."""
    return normalize_review(
        review(
            "correctness",
            _package(
                checks=[
                    {"command": "pytest", "passed": False, "exit_code": 1, "excerpt": "1 failed"}
                ]
            ),
        ),
        "correctness",
    )


def _clean() -> dict:
    return normalize_review(review("edge_cases", _package()), "edge_cases")


def _unfounded_block() -> dict:
    """BLOCK sem evidência critical: deve ser ignorado, nunca escalado."""
    return {
        "schema_version": 1,
        "reviewer": "security",
        "verdict": "BLOCK",
        "severity": "high",
        "findings": [
            {
                "severity": "high",
                "reason_code": "SHELL_TRUE",
                "evidence": "subprocess.run(cmd, shell=True)",
                "message": "shell=True",
            }
        ],
        "summary": "security: achado sem critical.",
    }


def test_clean_review_no_effect():
    decision, meta = apply_reviews(PASS, [_clean()], ["edge_cases"])
    assert decision.outcome == "PASS"
    assert meta["blocked_by"] == []
    assert meta["concerns"] == 0


def test_unfounded_block_is_ignored():
    decision, meta = apply_reviews(PASS, [_unfounded_block()], ["security"])
    assert decision.outcome == "PASS"
    assert "security" in meta["ignored_blocks"]
    assert meta["concerns"] == 1


def test_honorable_block_escalates():
    decision, meta = apply_reviews(PASS, [_block()], ["security"])
    assert decision.outcome == "ESCALATE"
    assert decision.reason_code == "CRITICAL_FINDING"
    assert meta["blocked_by"][0]["reviewer"] == "security"


@pytest.mark.parametrize(
    "decision",
    [
        Decision("STOP", "DRY_RUN", True),
        Decision("STOP", "BLOCKED", True),
        Decision("ESCALATE", "SCOPE_VIOLATION", True),
        Decision("STOP", "MAX_ROUNDS", True),
    ],
)
def test_deterministic_outcomes_have_priority(decision):
    final, _ = apply_reviews(decision, [_block()], ["security"])
    assert final.outcome == decision.outcome
    assert final.reason_code == decision.reason_code


def test_concern_does_not_block():
    decision, meta = apply_reviews(PASS, [_concern()], ["correctness"])
    assert decision.outcome == "PASS"
    assert meta["concerns"] == 1


def test_honorable_block_requires_all_fields():
    block = _block()
    assert honorable_block(block)
    for field in ("reason_code", "evidence"):
        altered = {**block, "findings": [{**block["findings"][0], field: ""}]}
        assert not honorable_block(altered)


@pytest.mark.parametrize("bad", [{}, {"reviewer": "nope"}, {"verdict": "MAYBE"}])
def test_invalid_review_becomes_error(bad):
    result = normalize_review(bad, "correctness")
    assert result["verdict"] == "ERROR"


def test_overlay_does_not_mutate_input():
    original = Decision("PASS", "CHECKS_GREEN", True)
    apply_reviews(original, [_block()], ["security"])
    assert original == PASS


def test_adapter_error_is_ignored_for_decision():
    """Review ERROR (adapter falhou) não bloqueia nem aprova indevidamente."""
    err = normalize_review(
        {
            "reviewer": "security",
            "verdict": "ERROR",
            "severity": "low",
            "findings": [],
            "summary": "adapter falhou",
        },
        "security",
    )
    decision, meta = apply_reviews(PASS, [err], ["security"])
    assert decision.outcome == "PASS"
    assert meta["errors"] == ["security"]
