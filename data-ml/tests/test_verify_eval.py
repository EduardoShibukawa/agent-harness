"""Tests for data-ml/verify_eval.py: Gold path resolution and answer-key mining."""

from __future__ import annotations

import importlib.util
import json
from pathlib import Path

import pytest

_MODULE_PATH = Path(__file__).resolve().parents[1] / "verify_eval.py"
_SPEC = importlib.util.spec_from_file_location("verify_eval", _MODULE_PATH)
assert _SPEC is not None and _SPEC.loader is not None
verify_eval = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(verify_eval)


def _write_harness(repo: Path, project: str = "agent-harness") -> None:
    repo.mkdir(parents=True, exist_ok=True)
    (repo / "harness.yaml").write_text(f"version: 1\nproject_name: {project}\n", encoding="utf-8")


def _write_parquet(path: Path, rows: list[tuple]) -> None:
    import duckdb

    path.parent.mkdir(parents=True, exist_ok=True)
    con = duckdb.connect()
    con.execute(
        "CREATE TABLE t (record_id VARCHAR, title VARCHAR, content_redacted VARCHAR, "
        "pain_score DOUBLE, agent VARCHAR, model VARCHAR)"
    )
    con.executemany("INSERT INTO t VALUES (?, ?, ?, ?, ?, ?)", rows)
    con.execute(f'COPY t TO "{path}" (FORMAT PARQUET)')
    con.close()


def test_project_name_reads_harness_yaml(tmp_path: Path) -> None:
    _write_harness(tmp_path, "my-project")
    assert verify_eval.project_name(tmp_path) == "my-project"
    (tmp_path / "harness.yaml").write_text("version: 1\n", encoding="utf-8")
    assert verify_eval.project_name(tmp_path) == ""


def test_resolve_gold_path_project_scan_and_fallback(tmp_path: Path) -> None:
    _write_harness(tmp_path, "agent-harness")
    project_gold = (
        tmp_path / ".storage/medallion/projects/agent-harness/gold/session_signals.parquet"
    )
    _write_parquet(project_gold, [("a", "t", "c", 0.5, "ag", "m")])
    assert verify_eval.resolve_gold_path(tmp_path) == project_gold

    project_gold.unlink()
    scanned = tmp_path / ".storage/medallion/projects/other/gold/session_signals.parquet"
    _write_parquet(scanned, [("a", "t", "c", 0.5, "ag", "m")])
    (tmp_path / "harness.yaml").write_text("version: 1\nproject_name: no-match\n", encoding="utf-8")
    assert verify_eval.resolve_gold_path(tmp_path) == scanned

    scanned.unlink()
    fallback = tmp_path / ".storage/medallion/gold/session_signals.parquet"
    _write_parquet(fallback, [("a", "t", "c", 0.5, "ag", "m")])
    assert verify_eval.resolve_gold_path(tmp_path) == fallback


def test_resolve_gold_path_missing_returns_none(tmp_path: Path) -> None:
    assert verify_eval.resolve_gold_path(tmp_path) is None


def test_expected_markers() -> None:
    text = "header\nexpected: alpha\nexpected:   \nexpected: beta\nplain\n"
    assert verify_eval.expected_markers(text) == ["alpha", "beta"]


def test_mine_eval_cases_reads_project_gold(tmp_path: Path) -> None:
    _write_harness(tmp_path)
    gold = tmp_path / ".storage/medallion/projects/agent-harness/gold/session_signals.parquet"
    _write_parquet(
        gold,
        [
            ("r1", "title one", "content one", 0.9, "impl", "m1"),
            ("r2", "title two", "content two", 0.4, "rev", "m2"),
            ("r3", "title three", "content three", 0.1, "impl", "m3"),
        ],
    )
    cases = verify_eval.mine_eval_cases("bot", str(tmp_path))
    assert [c["case_id"] for c in cases] == ["bot:r1", "bot:r2"]
    assert cases[0]["pain_score"] == 0.9
    assert cases[0]["source"] == "session_signals.parquet"


def test_mine_eval_cases_missing_gold_raises(tmp_path: Path) -> None:
    with pytest.raises(FileNotFoundError):
        verify_eval.mine_eval_cases("bot", str(tmp_path))


def test_append_expected_cases_dedupes(tmp_path: Path) -> None:
    ak = tmp_path / ".hkit/bots/bot/answer-key.md"
    ak.parent.mkdir(parents=True)
    ak.write_text("expected: bot:existing\nexpected: bot:r1\n", encoding="utf-8")

    cases = [
        {"case_id": "bot:existing"},
        {"case_id": "bot:r1"},
        {"case_id": "bot:r2"},
        {"case_id": ""},
    ]
    appended = verify_eval.append_expected_cases("bot", str(tmp_path), cases)
    assert appended == 1
    assert ak.read_text(encoding="utf-8").count("expected: bot:r2") == 1


def test_verify_eval_writes_verdict(tmp_path: Path) -> None:
    ak = tmp_path / ".hkit/bots/bot/answer-key.md"
    ak.parent.mkdir(parents=True)
    ak.write_text("expected: alpha\nexpected: beta\n", encoding="utf-8")
    out = tmp_path / ".hkit/bots/bot/outputs/output.md"
    out.parent.mkdir(parents=True)
    out.write_text("alpha present", encoding="utf-8")

    verdict = verify_eval.verify_eval("bot", str(tmp_path), str(ak))
    assert verdict["matched_count"] == 1
    assert verdict["expected_count"] == 2
    assert pytest.approx(verdict["pass_rate"]) == 0.5
    written = json.loads((tmp_path / ".hkit/bots/bot/verdict.json").read_text(encoding="utf-8"))
    assert written == verdict
