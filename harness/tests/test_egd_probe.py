"""Contract tests for the EGD probe (harness/egd_probe/).

The probe compares development *processes* (TDD/BDD/ATDD/SbE/EGD/EGD-agent/
property) under a shared model, spec and hidden suite. These tests guard the parts that
can be checked without spending LLM calls:

  * the prompt catalogue + the honest EGD hierarchy (TDD is EGD, not its peer),
  * the token/cost JSONL summariser,
  * fail-closed grading (no implementation => quality 0, tests_executed 0),
  * report aggregation (invalid runs excluded; by-level summary rendered),
  * fixture/DOMAINS integrity (every declared fixture exists).

All data is synthetic and in-memory; no network, no .storage/ writes.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
PROBE = ROOT / "harness" / "egd_probe"
# The probe modules use `from prompts import ...` (they are run as scripts with
# their own directory on sys.path); mirror that here instead of importing as a
# package, so no source changes are needed just to make them importable.
sys.path.insert(0, str(PROBE))

import prompts  # noqa: E402
import report  # noqa: E402
import runner  # noqa: E402


# ---------------------------------------------------------------------------
# Prompt catalogue + EGD hierarchy
# ---------------------------------------------------------------------------
def test_approach_catalogue_is_exactly_the_declared_ten() -> None:
    assert prompts.APPROACHES == (
        "baseline",
        "test_after",
        "tdd",
        "bdd",
        "atdd",
        "sbe",
        "egd",
        "egd_agent",
        "egd_judicious",
        "property",
    )


def test_hierarchy_partitions_the_approaches_without_overlap() -> None:
    """EGD is the umbrella for TDD/BDD/ATDD/SbE — not a sibling to them."""
    assert prompts.CONTROL == ("baseline", "test_after")
    assert prompts.EGD_FAMILY == ("tdd", "bdd", "atdd", "sbe", "egd")
    assert prompts.EGD_AGENT == ("egd_agent", "egd_judicious")
    assert prompts.BEYOND_EXAMPLES == ("property",)

    levels = prompts.CONTROL + prompts.EGD_FAMILY + prompts.EGD_AGENT + prompts.BEYOND_EXAMPLES
    assert len(levels) == len(set(levels)), "hierarchy levels must be disjoint"
    assert set(levels) == set(prompts.APPROACHES), "hierarchy must cover every approach"


@pytest.mark.parametrize("approach", prompts.APPROACHES)
@pytest.mark.parametrize("domain", tuple(prompts.DOMAIN_CFG))
def test_every_prompt_builds_and_is_domain_specific(approach: str, domain: str) -> None:
    text = prompts.build_prompt(approach, domain)
    cfg = prompts.DOMAIN_CFG[domain]
    assert len(text) > 200
    assert cfg["impl"] in text, "prompt must name the implementation file"
    assert "domain_spec.md" in text, "prompt must point to the domain expert spec"
    # No unresolved format placeholders should survive .format(**cfg).
    assert "{" not in text and "}" not in text


def test_build_prompt_rejects_unknown_approach_and_domain() -> None:
    with pytest.raises(ValueError, match="unknown approach"):
        prompts.build_prompt("nope", "simple")
    with pytest.raises(ValueError, match="unknown domain"):
        prompts.build_prompt("tdd", "nope")


def test_readme_cites_both_primary_sources() -> None:
    """The two first-hand EGD histories anchor the report's honest framing."""
    readme = (PROBE / "README.md").read_text(encoding="utf-8")
    assert "cucumber.io/blog/bdd/example-guided-development" in readme
    assert "JoshuaKerievsky/example-guided-a-brief-history" in readme
    # The cost caveat that justifies weighing overhead, not just quality.
    assert "judicious in the automation of examples" in readme


def test_readme_cites_judge_hallucination_talk() -> None:
    """The ZoomInfo talk justifies our deterministic, receipt-based grader."""
    readme = (PROBE / "README.md").read_text(encoding="utf-8")
    assert "Your LLM Judge Is Hallucinating Too" in readme
    assert "Brian Kennedy" in readme
    assert "ZoomInfo" in readme
    # The 65% judge accuracy is the measured caution that motivates fail-closed
    # grading from executed tests, never an LLM verdict.
    assert "65%" in readme


def test_egd_agent_prompt_drops_the_human_ceremony() -> None:
    text = prompts.build_prompt("egd_agent", "feature")
    assert "ONE" in text
    assert "one pass" in text
    assert "one at a time" not in text.lower() or "do not drip-feed" in text.lower()


def test_domain_hints_do_not_leak_between_arms() -> None:
    """Only the process differs: no arm may receive a hint/property cue that
    another arm lacks. The auditor found {hint} in tdd/egd_agent and {property}
    only in property, which contaminated the comparison (ZoomInfo-style defect:
    the judge/arm saw information the others did not)."""
    for domain in prompts.DOMAIN_CFG:
        cfg = prompts.DOMAIN_CFG[domain]
        hint = cfg["hint"]
        prop = cfg["property"]
        for approach in prompts.APPROACHES:
            text = prompts.build_prompt(approach, domain)
            if approach == "property":
                assert prop in text, "property arm must carry the property cue"
            else:
                assert hint not in text, f"{approach}/{domain} leaked the domain hint"
                assert prop not in text, f"{approach}/{domain} leaked the property cue"


def test_egd_agent_is_distinct_from_property() -> None:
    """egd_agent (one-pass spec with examples+acceptance+invariants) must not
    borrow property's generated-grid/metamorphic vocabulary."""
    a = prompts.build_prompt("egd_agent", "feature").lower()
    p = prompts.build_prompt("property", "feature").lower()
    assert "metamorphic" not in a
    assert "generated grids" not in a
    assert "itertools" not in a
    assert "metamorphic" in p or "invariants" in p


def test_egd_judicious_aligns_with_all_four_sources() -> None:
    text = prompts.build_prompt("egd_judicious", "discovery").lower()
    assert "ask_expert.py" in text
    assert "negative" in text
    assert "receipt" in text
    assert "metamorphic" not in text
    assert "generated grids" not in text
    assert "itertools" not in text


# SPEC-H35:AC-1 — the test_after control separates self-tests from test-first EGD.
def test_test_after_control_writes_tests_only_after_implementation() -> None:
    """AC-1: the second control isolates test-writing from test-first EGD."""
    assert "test_after" in prompts.CONTROL
    text = prompts.build_prompt("test_after", "simple")
    cfg = prompts.DOMAIN_CFG["simple"]
    assert cfg["impl"] in text and cfg["fn"] in text
    assert "domain_spec.md" in text
    assert "FIRST" in text and "THEN" in text
    assert "<= 60" in text
    assert "test_aging_after.py" in text
    assert "python -m pytest -q" in text
    assert "test-first" in text.lower()


# SPEC-H35:AC-1 — no arm keeps a domain-shaped rule checklist.
@pytest.mark.parametrize("domain", tuple(prompts.DOMAIN_CFG))
def test_egd_judicious_has_no_domain_shaped_rule_examples(domain: str) -> None:
    """AC-1: no implicit domain rule checklist (caps/floors, rounding ties,
    idempotent replays, unknown inputs) may bias this arm."""
    text = prompts.build_prompt("egd_judicious", domain).lower()
    for phrase in ("caps/floors", "rounding ties", "idempotent replays", "unknown inputs"):
        assert phrase not in text, f"egd_judicious/{domain} leaked {phrase!r}"
    # De-confounded essentials must survive the edit.
    assert "ask_expert.py" in text
    assert "negative" in text
    assert "random.random(42)" in text
    assert "python -m pytest -q" in text
    assert "receipt audit" in text


def test_property_cue_is_identical_and_domain_agnostic() -> None:
    """AC-1: the property cue is one shared, domain-agnostic instruction —
    never an itemized hidden-rule checklist for a single domain."""
    expected = (
        "conservation, monotonicity, idempotency, and boundary invariants "
        "over the public API using bounded random.Random(42) sequences"
    )
    props = {domain: cfg["property"] for domain, cfg in prompts.DOMAIN_CFG.items()}
    assert len(set(props.values())) == 1, "property cue must be identical across domains"
    for domain, prop in props.items():
        assert prop == expected, f"{domain}: property cue must be domain-agnostic"
        for leak in ("days<=0", "coupon", "vip", "promo", "invoice", "ledger", "anchor_day"):
            assert leak not in prop.lower(), f"{domain}: property cue leaked {leak!r}"


def test_no_domain_rule_checklist_leaks_into_any_arm() -> None:
    """AC-1: zero domain-rule leakage across *all* arms, not just property."""
    leaks = ("caps/floors", "rounding ties", "idempotent replays", "unknown inputs")
    for domain in prompts.DOMAIN_CFG:
        for approach in prompts.APPROACHES:
            text = prompts.build_prompt(approach, domain).lower()
            for phrase in leaks:
                assert phrase not in text, f"{approach}/{domain} leaked {phrase!r}"


# ---------------------------------------------------------------------------
# JSONL step_finish summariser
# ---------------------------------------------------------------------------
def _step(in_tok: int, out_tok: int, reason_tok: int, cost: float) -> str:
    return json.dumps(
        {
            "type": "step_finish",
            "part": {
                "tokens": {"input": in_tok, "output": out_tok, "reasoning": reason_tok},
                "cost": cost,
            },
        }
    )


def test_summary_parses_only_step_finish_events() -> None:
    lines = "\n".join(
        [
            "not json at all",
            json.dumps({"type": "step_start"}),
            _step(10, 5, 2, 0.01),
            _step(20, 7, 3, 0.02),
        ]
    )
    got = runner._summary(lines)
    assert got == {
        "llm_calls": 2,
        "tokens_input": 30,
        "tokens_output": 12,
        "tokens_reasoning": 5,
        "tokens_active": 47,
        "cost_usd": 0.03,
    }


def test_summary_handles_empty_and_partial_stdout() -> None:
    assert runner._summary("")["llm_calls"] == 0
    partial = _step(4, 0, 0, "not-a-number")
    got = runner._summary(partial)
    assert got["tokens_active"] == 4
    assert got["cost_usd"] == 0.0, "non-numeric cost must not crash the summariser"


# ---------------------------------------------------------------------------
# Fail-closed grading
# ---------------------------------------------------------------------------
def test_grade_without_implementation_is_fail_closed(tmp_path: Path) -> None:
    """No implementation file => no pytest run, quality 0, tests_executed 0."""
    got = runner._grade(tmp_path, "simple")
    assert got["tests_executed"] == 0
    assert got["tests_passed"] == 0
    assert got["quality"] == 0.0
    assert got["error"].startswith("no ")


# ---------------------------------------------------------------------------
# Report aggregation
# ---------------------------------------------------------------------------
def _row(approach: str, quality: float, *, tests: int = 10, active: int = 100) -> dict:
    return {
        "approach": approach,
        "tests_executed": tests,
        "quality": quality,
        "tokens_active": active,
        "tokens_input": active - 20,
        "tokens_output": 20,
        "wall_sec": 50.0,
        "llm_calls": 5,
        "cost_usd": 0.01,
    }


def test_median_is_deterministic_and_empty_safe() -> None:
    assert report._med([1, 3]) == 2.0
    assert report._med([1, 2, 3, 4]) == 2.5
    assert report._med([]) == 0.0


def test_median_keeps_four_decimals_so_09973_is_not_rounded_to_1() -> None:
    """The auditor proved round(0.9973, 2) rendered a false perfect 1.0."""
    assert report._med([0.9973]) == 0.9973
    assert report._med([0.9973, 0.9973, 0.9973]) == 0.9973
    assert report._med([1.0]) == 1.0


def test_perfect_requires_both_all_tests_and_clean_rc() -> None:
    assert report._perfect({"tests_failed": 0, "agent_rc": 0})
    assert not report._perfect({"tests_failed": 1, "agent_rc": 0})
    assert not report._perfect({"tests_failed": 0, "agent_rc": 124})
    assert not report._perfect({"tests_failed": 0, "agent_rc": None})


def test_report_marks_nonzero_rc_timeout_explicitly() -> None:
    rows = [
        _row("property", 0.9973),
        _row("property", 1.0),
        {**_row("property", 0.9973), "agent_rc": 124},
    ]
    text = report._report("feature", rows)
    assert "0.9973" in text, "median must not be disguised as 1.0"
    assert "nonzero_rc" in text
    assert "`124` = timeout" in text
    assert "incomplete executions" in text


def test_fmt_excludes_invalid_runs_from_medians() -> None:
    rows = [
        _row("baseline", 1.0, active=100),
        _row("baseline", 0.0, tests=0, active=999999),
    ]
    text = report._fmt(rows)
    line = next(line for line in text.splitlines() if line.startswith("| baseline |"))
    # n=2 but valid=1; median must come only from the valid run.
    assert line.startswith("| baseline | 2 | 1 | 1.0 | 100 |")
    assert "999999" not in line
    assert line.endswith("| - | - | - | 1/1 | 0 |")


def test_level_summary_groups_by_hierarchy_not_flat_name() -> None:
    rows = [
        _row("baseline", 1.0),
        _row("tdd", 0.9),
        _row("bdd", 1.0),
        _row("egd_agent", 0.8),
        _row("property", 0.95),
    ]
    text = report._level_summary(rows)
    assert "CONTROL (no examples first)" in text
    assert "EGD FAMILY" in text
    assert "EGD AGENT" in text
    assert "BEYOND EXAMPLES" in text
    # Counts reflect hierarchy membership, not flat approach names: EGD FAMILY
    # holds tdd+bdd (2 runs); the other levels hold one run each.
    expected = {"CONTROL": 1, "EGD FAMILY": 2, "EGD AGENT": 1, "BEYOND EXAMPLES": 1}
    for label, count in expected.items():
        line = next(line for line in text.splitlines() if label in line)
        assert f"| {count} |" in line, f"{label} should aggregate {count} run(s)"


def test_report_renders_honest_framing_and_fail_closed_rule() -> None:
    text = report._report("feature", [_row("baseline", 1.0), _row("tdd", 1.0)])
    assert "# EGD Probe — feature domain" in text
    assert "Comparison by EGD level" in text
    assert "Fail-closed rule" in text
    assert "TDD/BDD/ATDD/SbE are all the SAME umbrella" in text
    assert "Per-approach detail" in text
    assert "outcome and cost, not" in text and "process fidelity" in text


# ---------------------------------------------------------------------------
# Fixture / DOMAINS integrity
# ---------------------------------------------------------------------------
def test_every_declared_domain_fixture_exists() -> None:
    for domain, (spec, hidden, _impl, _hidden_name) in runner.DOMAINS.items():
        assert (runner.FIXTURES / spec).is_file(), f"{domain}: missing spec {spec}"
        assert (runner.FIXTURES / hidden).is_file(), f"{domain}: missing hidden suite {hidden}"


# ---------------------------------------------------------------------------
# Process receipts, JUnitXML grader, discovery domain & v2 report
# ---------------------------------------------------------------------------
def _tool(tool: str, inp: dict, *, exit_code: int = 0) -> str:
    return json.dumps(
        {
            "type": "tool_use",
            "part": {
                "tool": tool,
                "state": {
                    "status": "error" if exit_code else "completed",
                    "input": inp,
                    "metadata": {"metadata": {"exit": exit_code}},
                },
            },
        }
    )


def test_process_receipts_detects_test_first_red_green_and_expert() -> None:
    jsonl = "\n".join(
        [
            _tool("shell", {"command": "python ask_expert.py ask consumption_order"}),
            _tool("write", {"path": "test_ledger_judicious.py"}),
            _tool("shell", {"command": "python -m pytest -q"}, exit_code=1),
            _tool("write", {"path": "ledger.py"}),
            _tool("shell", {"command": "python -m pytest -q"}, exit_code=0),
        ]
    )
    got = runner._process_receipts(jsonl, "ledger.py")
    assert got["tool_calls"] == 5
    assert got["test_files_written"] == ["test_ledger_judicious.py"]
    assert got["test_before_impl"] is True
    assert got["saw_red"] is True
    assert got["red_before_green"] is True
    assert got["final_local_pytest_pass"] is True
    assert got["ask_expert_calls"] == 1
    assert got["ask_expert_before_impl"] is True

    # Baseline: writes impl directly without tests or expert.
    base_got = runner._process_receipts(_tool("write", {"path": "ledger.py"}), "ledger.py")
    assert base_got["test_before_impl"] is False
    assert base_got["saw_red"] is False
    assert base_got["red_before_green"] is False
    assert base_got["ask_expert_before_impl"] is False


def test_grade_isolates_conftest_and_marks_collection_error_fail_closed(tmp_path: Path) -> None:
    # Hostile conftest in sandbox would break collection unless --noconftest is passed.
    (tmp_path / "conftest.py").write_text("raise RuntimeError('hostile conftest')\n", encoding="utf-8")
    (tmp_path / "aging.py").write_text(
        "def classify_aging(days, today):\n"
        "    if days <= 0: return 'current'\n"
        "    if days <= 30: return '1-30'\n"
        "    if days <= 60: return '31-60'\n"
        "    return '61+'\n",
        encoding="utf-8",
    )
    ok = runner._grade(tmp_path, "simple")
    assert ok["tests_executed"] == 14
    assert ok["quality"] == 1.0
    assert ok["collection_error"] is False
    assert ok["all_rules_pass"] is True

    # Syntax error in billing.py triggers collection error -> fail-closed tests_executed=0.
    bad_dir = tmp_path / "bad"
    bad_dir.mkdir()
    (bad_dir / "billing.py").write_text("def broken(:\n", encoding="utf-8")
    bad = runner._grade(bad_dir, "feature")
    assert bad["collection_error"] is True
    assert bad["tests_executed"] == 0
    assert bad["quality"] == 0.0
    assert bad["rule_quality"] == 0.0
    assert bad["all_rules_pass"] is False


def test_discovery_expert_server_and_hidden_suite(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    import os
    import subprocess

    import discovery

    discovery.setup_discovery_sandbox(tmp_path)
    cli = tmp_path / "ask_expert.py"
    assert cli.is_file()
    # Oracle code must never be embedded inside the sandbox client.
    assert "RefLedger" not in cli.read_text(encoding="utf-8")

    assert discovery.MAX_EXPERT_QUERIES == 5
    assert discovery.MAX_STEPS_PER_CHECK == 12
    with discovery.ExpertServer(max_queries=2) as srv:
        env = {**os.environ, "EXPERT_SOCK": srv.socket_path}
        # topics is free
        p_topics = subprocess.run([sys.executable, str(cli), "topics"], capture_output=True, text=True, env=env)
        assert p_topics.returncode == 0
        assert json.loads(p_topics.stdout)["ok"] is True

        # prose 'ask' is disabled in CLI (check-only example discovery)
        p_ask = subprocess.run(
            [sys.executable, str(cli), "ask", "consumption_order"], capture_output=True, text=True, env=env
        )
        assert p_ask.returncode == 2

        # > MAX_STEPS_PER_CHECK steps rejected without spending budget
        too_many = json.dumps([{"op": "add_account", "args": [f"a{i}", 10]} for i in range(13)])
        p_big = subprocess.run([sys.executable, str(cli), "check", too_many], capture_output=True, text=True, env=env)
        assert json.loads(p_big.stdout)["ok"] is False

        # 1st check
        steps = json.dumps(
            [
                {"op": "add_account", "args": ["a1", 500]},
                {"op": "grant_credits", "args": ["a1", "g1", 300, "2026-03-01", "promo"]},
                {"op": "balance", "args": ["a1", "2026-03-01"]},
            ]
        )
        p_chk1 = subprocess.run([sys.executable, str(cli), "check", steps], capture_output=True, text=True, env=env)
        chk_data = json.loads(p_chk1.stdout)
        assert chk_data["ok"] is True and chk_data["results"][-1]["result"] == 300
        assert chk_data["budget_remaining"] == 1

        # 2nd check uses remaining budget
        p_chk2 = subprocess.run([sys.executable, str(cli), "check", steps], capture_output=True, text=True, env=env)
        assert json.loads(p_chk2.stdout)["budget_remaining"] == 0

        # 3rd check exceeds budget=2
        p_over = subprocess.run([sys.executable, str(cli), "check", steps], capture_output=True, text=True, env=env)
        assert json.loads(p_over.stdout)["ok"] is False

        receipts = srv.receipts()
        assert receipts["expert_queries_used"] == 2
        assert receipts["expert_budget_exceeded"] is True

    # Authoritative RefLedger passes 100% of the discovery hidden suite via _grade.
    grade_dir = tmp_path / "grade_ok"
    grade_dir.mkdir()
    (grade_dir / "ledger.py").write_text(
        "import sys\nsys.path.insert(0, %r)\nfrom discovery import RefLedger as CreditLedger\n" % str(PROBE),
        encoding="utf-8",
    )
    monkeypatch.setenv("PYTHONDONTWRITEBYTECODE", "1")
    graded = runner._grade(grade_dir, "discovery")
    assert graded["tests_executed"] > 0
    assert graded["tests_failed"] == 0
    assert graded["rule_quality"] == 1.0
    assert graded["all_rules_pass"] is True


def test_report_renders_v2_receipt_columns_and_rule_quality() -> None:
    rows = [
        {
            **_row("egd_judicious", 1.0),
            "rule_quality": 1.0,
            "test_before_impl": True,
            "red_before_green": True,
        },
        {
            **_row("baseline", 0.8),
            "rule_quality": 0.75,
            "test_before_impl": False,
            "red_before_green": False,
        },
    ]
    text = report._report("discovery", rows)
    assert "| rule_q |" in text
    assert "| test_first |" in text
    assert "| red_green |" in text
    assert "Deterministic process receipts" in text


def test_artifact_receipts_detect_real_vs_decorative_gherkin(tmp_path: Path) -> None:
    (tmp_path / "ledger.feature").write_text("Feature: L\n  Scenario: One\n    Given x\n", encoding="utf-8")
    (tmp_path / "test_ledger_bdd.py").write_text("def test_x():\n    assert True\n", encoding="utf-8")
    decorative = runner._artifact_receipts(tmp_path)
    assert decorative["feature_scenarios"] == 1
    assert decorative["gherkin_bound"] is False
    assert decorative["local_test_lines"] == 2

    (tmp_path / "test_ledger_bdd.py").write_text(
        "from pathlib import Path\ndef test_x():\n    assert 'Scenario:' in Path('ledger.feature').read_text()\n",
        encoding="utf-8",
    )
    bound = runner._artifact_receipts(tmp_path)
    assert bound["gherkin_bound"] is True
    assert bound["local_test_lines"] == 3
