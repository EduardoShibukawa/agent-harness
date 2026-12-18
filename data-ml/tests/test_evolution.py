"""SPEC-H60 T01 — boundary cases for evidence collection and classification."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from hkit_data import evolution


def _write(repo: Path, rel: str, payload: object) -> None:
    (repo / rel).parent.mkdir(parents=True, exist_ok=True)
    (repo / rel).write_text(json.dumps(payload), encoding="utf-8")


def _seeded_repo(tmp_path: Path) -> Path:
    """One artifact per source, one unknown rule (unclear), one malformed line."""
    repo = tmp_path / "repo"
    _write(repo, ".storage/receipts/latest.json", {"verdict": "FAIL", "summary": "fail"})
    _write(
        repo,
        ".storage/verify/runs/r1.json",
        {"findings": [{"rule_id": "HG-CONFIG-INVALID", "severity": "error"}]},
    )
    score = {
        "validation_verdict": {"findings": [{"code": "SCOPE", "severity": "warn"}]},
        "hard_gates": [{"id": "SLOP-BUDGET", "status": "FAIL", "evidence": "over"}],
    }
    _write(repo, ".storage/judge/score.json", score)
    _write(repo, ".storage/harness/runs/run_1/verdict.json", {"metrics": {"cost_cents": 30}})
    _write(repo, ".storage/harness/runs/run_1/meta.json", {"budget_cents": 10})
    deny = {"decision": "deny", "rule_id": "HG-BRONZE-READONLY", "reason": "write"}
    mystery = {"decision": "deny", "rule_id": "HG-MYSTERY", "reason": "unknown"}
    events = repo / ".storage/harness/hook_events.jsonl"
    events.parent.mkdir(parents=True, exist_ok=True)
    events.write_text(f"{json.dumps(deny)}\n{json.dumps(mystery)}\nnot-json\n", encoding="utf-8")
    return repo


def test_collects_every_source_and_its_costs(tmp_path: Path) -> None:
    evidence, costs, malformed = evolution.collect(_seeded_repo(tmp_path))
    assert {item["source"] for item in evidence} == set(evolution.SOURCES)
    assert malformed == 1 and costs["cost_cents"] == 30 and costs["over_budget_runs"] == 1


def test_report_is_written_only_under_storage(tmp_path: Path) -> None:
    repo = _seeded_repo(tmp_path)
    path = evolution.write_report(repo, evolution.build_report(repo))
    assert path == repo / evolution.REPORT_REL
    assert json.loads(path.read_text(encoding="utf-8"))["action"] == "report_only"
    assert [p for p in repo.rglob("*") if p.is_file() and ".storage" not in p.parts] == []


@pytest.mark.parametrize(
    ("mechanism", "category"),
    [
        ("hook-denial:HG-BRONZE-READONLY", evolution.CORE),
        ("verify:HG-CONFIG-INVALID", evolution.PROJECT),
        ("cost:over-budget", evolution.PROJECT),
        ("verify:HG-NEW-UNKNOWN", evolution.UNCLEAR),
    ],
)
def test_classify_splits_project_core_and_unclear(mechanism: str, category: str) -> None:
    assert evolution.classify(mechanism) == category


def test_unclassified_findings_are_reported_not_changed(tmp_path: Path) -> None:
    repo = _seeded_repo(tmp_path)
    before = sorted(p for p in repo.rglob("*") if p.is_file())
    report = evolution.build_report(repo)
    assert {f["mechanism"] for f in report["findings"]} == {
        "receipt:fail",
        "verify:HG-CONFIG-INVALID",
        "hook-denial:HG-BRONZE-READONLY",
        "review:SCOPE",
        "review:SLOP-BUDGET",
        "cost:over-budget",
    }
    assert [f["mechanism"] for f in report["unclassified"]] == ["hook-denial:HG-MYSTERY"]
    assert sorted(p for p in repo.rglob("*") if p.is_file()) == before
