"""Testes dos reviewers determinísticos reais (gauntlet.reviewers).

Cada lente deriva achados de sinais reais do pacote (diff + checks), com
`reason_code` e `evidence` ancorados. Nada aqui usa LLM ou cenários fictícios.
"""

from __future__ import annotations

import json

import pytest

from gauntlet import reviewers
from gauntlet.decision import Decision
from gauntlet.review import apply_reviews, honorable_block, normalize_review

REVIEWERS = ("security", "correctness", "simplicity", "edge_cases")


def _diff(*lines: str) -> str:
    return "\n".join(("+++ b/sample.py", *lines)) + "\n"


def _package(diff: str = "", checks: list[dict] | None = None) -> dict:
    return {
        "task": "tarefa de teste",
        "diff": diff,
        "verify": {"checks": checks or []},
    }


# --- contrato comum --------------------------------------------------------


@pytest.mark.parametrize("reviewer", REVIEWERS)
def test_contract_shape(reviewer):
    result = reviewers.review(reviewer, _package(_diff("+x = 1")))
    assert result["schema_version"] == 1
    assert result["reviewer"] == reviewer
    assert result["verdict"] in ("CLEAN", "CONCERN", "BLOCK", "ERROR")
    assert result["severity"] in ("low", "medium", "high", "critical")
    assert isinstance(result["findings"], list)
    assert isinstance(result["summary"], str) and result["summary"].strip()
    for finding in result["findings"]:
        assert finding["reason_code"].strip()
        assert finding["evidence"].strip()


@pytest.mark.parametrize("reviewer", REVIEWERS)
def test_deterministic(reviewer):
    package = _package(_diff("+value = int(user_input)", "+api_key = 'abcd1234abcd1234'"))
    assert reviewers.review(reviewer, package) == reviewers.review(reviewer, package)


def test_unknown_reviewer_is_error():
    result = reviewers.review("not_a_lens", _package(_diff("+x = 1")))
    assert result["verdict"] == "ERROR"
    assert result["findings"] == []


# --- security --------------------------------------------------------------


def test_security_flags_hardcoded_secret_and_redacts_evidence():
    # Token com prefixo reconhecido: dispara _SECRET_TOKEN e é mascarado por redact().
    secret = "ghp_abcdefghijklmnop1234"
    diff = _diff(f"+    api_key = '{secret}'")
    result = reviewers.review("security", _package(diff))
    assert result["verdict"] == "BLOCK"
    codes = [f["reason_code"] for f in result["findings"]]
    assert "HARDCODED_SECRET" in codes
    assert all(f["severity"] != "critical" or f["evidence"] for f in result["findings"])
    assert secret not in json.dumps(result, ensure_ascii=False)
    assert "[REDACTED]" in json.dumps(result, ensure_ascii=False)


def test_security_flags_eval_shell_sql_and_pickle():
    diff = _diff(
        "+    result = eval(argv[1])",
        "+    subprocess.run(cmd, shell=True)",
        '+    query = "SELECT * FROM t WHERE id=" + uid',
        "+    obj = pickle.loads(blob)",
    )
    result = reviewers.review("security", _package(diff))
    codes = {f["reason_code"] for f in result["findings"]}
    assert {"DANGEROUS_EVAL", "SHELL_TRUE", "SQL_STRING_BUILD", "PICKLE_LOAD"} <= codes
    assert result["verdict"] == "BLOCK"  # eval com input é critical


def test_security_clean_on_benign_diff():
    result = reviewers.review("security", _package(_diff("+    total = a + b")))
    assert result["verdict"] == "CLEAN"
    assert result["findings"] == []


# --- correctness -----------------------------------------------------------


def test_correctness_flags_failed_check():
    checks = [
        {
            "command": "python -m pytest -q",
            "passed": False,
            "exit_code": 1,
            "excerpt": "1 failed, 2 passed",
        }
    ]
    result = reviewers.review("correctness", _package(_diff("+x = 1"), checks))
    assert result["verdict"] == "CONCERN"
    assert any(f["reason_code"] == "CHECK_FAILED" for f in result["findings"])
    assert any("1 failed" in f["evidence"] for f in result["findings"])


def test_correctness_flags_removed_assert_and_swallowed_exception():
    diff = (
        "\n".join(
            (
                "+++ b/sample.py",
                "-    assert value > 0",
                "+    try:",
                "+        value = int(raw)",
                "+    except ValueError:",
                "+        pass",
            )
        )
        + "\n"
    )
    result = reviewers.review("correctness", _package(diff))
    codes = {f["reason_code"] for f in result["findings"]}
    assert {"ASSERT_REMOVED", "SWALLOWED_EXCEPTION"} <= codes


def test_correctness_flags_critical_todo():
    result = reviewers.review("correctness", _package(_diff("+    # TODO: critical bug here")))
    assert any(f["reason_code"] == "CRITICAL_TODO" for f in result["findings"])


# --- simplicity ------------------------------------------------------------


def test_simplicity_flags_large_diff_and_many_files():
    lines = [f"+    line_{i} = {i}" for i in range(reviewers._LARGE_DIFF_LINES + 1)]
    diff = (
        "\n".join([f"+++ b/file{i}.py" for i in range(reviewers._LARGE_FILE_COUNT + 1)] + lines)
        + "\n"
    )
    result = reviewers.review("simplicity", _package(diff))
    codes = {f["reason_code"] for f in result["findings"]}
    assert {"LARGE_FILE_COUNT", "LARGE_DIFF"} <= codes
    assert result["verdict"] == "CONCERN"


def test_simplicity_flags_large_added_function():
    body = ["+def big():"]
    body += [f"+    x_{i} = {i}" for i in range(reviewers._LARGE_FUNCTION_LINES + 1)]
    result = reviewers.review("simplicity", _package("\n".join(body) + "\n"))
    assert any(f["reason_code"] == "LARGE_FUNCTION" for f in result["findings"])


# --- edge_cases ------------------------------------------------------------


def test_edge_cases_flags_unvalidated_parse_and_unchecked_index():
    diff = _diff("+    value = int(raw)", "+    first = items[0]")
    result = reviewers.review("edge_cases", _package(diff))
    codes = {f["reason_code"] for f in result["findings"]}
    assert {"UNVALIDATED_PARSE", "UNCHECKED_INDEX"} <= codes


def test_edge_cases_flags_none_comparison():
    result = reviewers.review("edge_cases", _package(_diff("+    if value == None:")))
    assert any(f["reason_code"] == "NONE_COMPARISON" for f in result["findings"])


def test_edge_cases_respects_visible_guard():
    diff = _diff("+    if raw:", "+    value = int(raw)")
    result = reviewers.review("edge_cases", _package(diff))
    assert not any(f["reason_code"] == "UNVALIDATED_PARSE" for f in result["findings"])


# --- guardrails (integração com review.py) ---------------------------------


def test_honorable_block_requires_critical_reason_and_evidence():
    good = reviewers.review("security", _package(_diff("+api_key = 'ghp_abcdefghijklmnop1234'")))
    assert honorable_block(good)
    normalized = normalize_review(good, "security")
    assert honorable_block(normalized)

    unfounded = dict(good, findings=[dict(good["findings"][0], severity="high")])
    assert not honorable_block(unfounded)
    no_evidence = dict(good, findings=[dict(good["findings"][0], evidence="")])
    assert not honorable_block(no_evidence)


def test_block_escalates_but_never_auto_merges():
    block = reviewers.review("security", _package(_diff("+api_key = 'ghp_abcdefghijklmnop1234'")))
    clean = reviewers.review("edge_cases", _package(_diff("+x = 1")))
    decision, meta = apply_reviews(
        Decision("PASS", "ALL_CHECKS_PASSED", True), [block, clean], REVIEWERS
    )
    assert decision.outcome == "ESCALATE"
    assert decision.reason_code == "CRITICAL_FINDING"
    assert meta["blocked_by"][0]["reason_code"] == "HARDCODED_SECRET"


def test_concern_does_not_escalate():
    concern = reviewers.review(
        "correctness",
        _package(
            _diff("+x = 1"),
            [{"command": "pytest", "passed": False, "exit_code": 1, "excerpt": "1 failed"}],
        ),
    )
    decision, meta = apply_reviews(
        Decision("PASS", "ALL_CHECKS_PASSED", True), [concern], REVIEWERS
    )
    assert decision.outcome == "PASS"
    assert meta["concerns"] == 1
