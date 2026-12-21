"""SPEC-H60 T01 — boundary cases for evidence collection and classification."""

from __future__ import annotations

import json
import random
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


# SPEC-H60:AC-1
# SPEC-H60:AC-2
# SPEC-H62:AC-7
def test_collects_every_source_and_its_costs(tmp_path: Path) -> None:
    evidence, costs, malformed = evolution.collect(_seeded_repo(tmp_path))
    assert {item["source"] for item in evidence} == set(evolution.SOURCES)
    assert malformed == 1 and costs["cost_cents"] == 30 and costs["over_budget_runs"] == 1


# SPEC-H60:AC-5
# SPEC-H60:AC-6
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


# SPEC-H61:AC-6 — repeated failures feed back with provenance; no silent threshold changes.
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


PROJECT_FINDING = {
    "mechanism": "verify:HG-CONFIG-INVALID",
    "source": "verify",
    "category": evolution.PROJECT,
    "rationale": "craft",
    "occurrences": 2,
    "evidence": [".storage/verify/runs/r1.json"],
}


def _proposal(paths: list[str], **change: object) -> dict:
    change.update(mechanism=PROJECT_FINDING["mechanism"], paths=paths)
    return evolution.build_proposals([PROJECT_FINDING], [change])[0]


# SPEC-H64:AC-5 — failures become learning proposals with provenance; no silent threshold changes.
# SPEC-H60:AC-3
def test_proposal_carries_evidence_shadow_approval_and_rollback() -> None:
    proposal = _proposal(["harness.yaml"])
    assert proposal["evidence"] == PROJECT_FINDING["evidence"]
    assert proposal["shadow"]["status"] == proposal["approval"] == "pending"
    assert "harness.yaml" in proposal["rollback"]
    assert proposal["status"] == evolution.PROPOSED


def test_success_rate_regression_rejects_and_clean_shadow_validates() -> None:
    proposal = _proposal([".hkit/rules.yaml"])
    regressed = evolution.shadow_evaluate(
        proposal, {"runs": 3, "success_rate": 0.8}, {"runs": 3, "success_rate": 0.5}
    )
    clean = evolution.shadow_evaluate(
        proposal, {"runs": 3, "success_rate": 0.5}, {"runs": 3, "success_rate": 0.6}
    )
    assert regressed["status"] == evolution.REJECTED and "regressed" in regressed["reason"]
    assert clean["status"] == evolution.VALIDATED and clean["approval"] == "pending"


@pytest.mark.parametrize(
    "path",
    [
        "crates/hkit-core/src/lib.rs",
        "schemas/harness_config.schema.json",
        ".storage/orchestrator/evolution_report.json",
        "data-ml/tests/test_evolution.py",
    ],
)
def test_floor_paths_and_fields_reject_a_proposal(path: str) -> None:
    by_path = _proposal([path])
    by_field = _proposal(["harness.yaml"], fields=["verify_rules"])
    assert by_path["status"] == by_field["status"] == evolution.REJECTED
    assert "protected path" in by_path["reason"] and "floor field" in by_field["reason"]
    clean_arms = ({"runs": 3, "success_rate": 0.1}, {"runs": 3, "success_rate": 0.9})
    assert evolution.shadow_evaluate(by_path, *clean_arms)["status"] == evolution.REJECTED


def test_shadow_decision_is_the_sign_of_the_success_rate_delta() -> None:
    rng = random.Random(0)
    proposal = _proposal([".hkit/rules.yaml"])
    for _ in range(25):
        base, cand = rng.random(), rng.random()
        decided = evolution.shadow_evaluate(
            proposal, {"runs": 2, "success_rate": base}, {"runs": 2, "success_rate": cand}
        )
        assert decided["status"] == (evolution.REJECTED if cand < base else evolution.VALIDATED)


CORE_FINDING = {
    "mechanism": "hook-denial:HG-BRONZE-READONLY",
    "source": "hook_denial",
    "category": evolution.CORE,
    "rationale": "fixed safety floor",
    "occurrences": 3,
    "evidence": [".storage/harness/hook_events.jsonl"],
    "detail": "GITHUB_TOKEN=ghp_1234567890abcdef",
}


# SPEC-H60:AC-4
# SPEC-H61:AC-6 — core failures become redacted issue drafts with provenance.
def test_core_finding_drafts_one_redacted_issue() -> None:
    draft = evolution.build_issue_drafts([CORE_FINDING])[0]
    assert draft["status"] == evolution.DRAFTED and draft["redactions"] == 1
    assert "ghp_1234567890abcdef" not in draft["body"]
    assert "Expected:" in draft["body"] and "Actual:" in draft["body"]
    assert CORE_FINDING["evidence"][0] in draft["body"]


@pytest.mark.parametrize(
    "known",
    [{"title": "HG-BRONZE-READONLY is ignored"}, "hg_bronze_readonly"],
    ids=["title", "text"],
)
def test_already_reported_mechanism_is_a_blocked_duplicate(known: object) -> None:
    draft = evolution.build_issue_drafts([CORE_FINDING], [known])[0]
    assert draft["status"] == evolution.DUPLICATE
    blocked = evolution.approve_issue(draft, opt_in=True, approved_by="owner")
    assert blocked["status"] == evolution.DUPLICATE and blocked["command"] is None


@pytest.mark.parametrize(
    ("opt_in", "approved_by"),
    [(False, "owner"), (True, None), (True, "  ")],
    ids=["no-opt-in", "no-approver", "blank-approver"],
)
def test_creation_is_blocked_without_opt_in_and_owner_approval(
    opt_in: bool, approved_by: str | None
) -> None:
    draft = evolution.build_issue_drafts([CORE_FINDING])[0]
    blocked = evolution.approve_issue(draft, opt_in=opt_in, approved_by=approved_by)
    assert blocked["status"] == evolution.DRAFTED and blocked["command"] is None
    assert blocked["approval"].startswith("blocked: ")


def test_approved_draft_hands_over_argv_and_creates_nothing(tmp_path: Path) -> None:
    before = sorted(p.name for p in tmp_path.rglob("*"))
    draft = evolution.build_issue_drafts([CORE_FINDING])[0]
    approved = evolution.approve_issue(draft, opt_in=True, approved_by="owner")
    assert approved["status"] == evolution.APPROVED
    assert approved["command"][:3] == ["gh", "issue", "create"]
    assert "pr" not in approved["command"]
    assert sorted(p.name for p in tmp_path.rglob("*")) == before


def test_report_drafts_only_core_findings_and_never_writes_markdown(tmp_path: Path) -> None:
    repo = _seeded_repo(tmp_path)
    _write(repo, evolution.KNOWN_ISSUES_REL, [{"title": "HG-BRONZE-READONLY write"}])
    drafts = evolution.build_report(repo)["issue_drafts"]
    assert [d["mechanism"] for d in drafts] == ["hook-denial:HG-BRONZE-READONLY"]
    assert drafts[0]["status"] == evolution.DUPLICATE
    assert list(repo.rglob("*.md")) == []


def test_unmeasured_shadow_and_unclear_finding_do_not_advance() -> None:
    pending = evolution.shadow_evaluate(_proposal(["harness.yaml"]), {"runs": 0}, {"runs": 0})
    assert pending["status"] == evolution.PROPOSED
    unclear = dict(PROJECT_FINDING, category=evolution.UNCLEAR)
    change = {"mechanism": PROJECT_FINDING["mechanism"], "paths": ["harness.yaml"]}
    assert evolution.build_proposals([unclear], [change]) == []
