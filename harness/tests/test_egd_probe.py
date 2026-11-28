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
def test_approach_catalogue_is_exactly_the_declared_eight() -> None:
    assert prompts.APPROACHES == (
        "baseline",
        "tdd",
        "bdd",
        "atdd",
        "sbe",
        "egd",
        "egd_agent",
        "property",
    )


def test_hierarchy_partitions_the_approaches_without_overlap() -> None:
    """EGD is the umbrella for TDD/BDD/ATDD/SbE — not a sibling to them."""
    assert prompts.CONTROL == ("baseline",)
    assert prompts.EGD_FAMILY == ("tdd", "bdd", "atdd", "sbe", "egd")
    assert prompts.EGD_AGENT == ("egd_agent",)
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
    assert line.endswith("| 1/1 | 0 |")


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
