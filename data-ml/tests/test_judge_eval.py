"""Judge evals: rubric as data, gold-set agreement, fail-closed inputs."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from hkit_data import judge_eval
from hkit_data.judge_eval import EvalError

_REPO_ROOT = Path(__file__).resolve().parents[2]
_RUBRIC_DIR = _REPO_ROOT / "evals" / "judge" / "artifact_discipline"


def test_seeded_gold_set_passes() -> None:
    report = judge_eval.run_eval(_RUBRIC_DIR / "rubric.json", _RUBRIC_DIR / "gold.jsonl")
    assert report["verdict"] == "PASS", report["failed_dimensions"]
    assert report["cases"] == 6
    assert report["predictor"] == {"kind": "deterministic"}
    assert len(report["rubric_sha"]) == 12
    for dim in report["dimensions"].values():
        assert dim["accuracy"] == 1.0
        assert dim["false_pass"] == 0
        assert dim["false_block"] == 0
        assert dim["kappa"] == 1.0


def _write_case(tmp_path: Path, body: str) -> Path:
    case = tmp_path / "case"
    case.mkdir()
    (case / "artifact").write_text(body, encoding="utf-8")
    return case


def _write_rubric(tmp_path: Path, pattern: str) -> Path:
    rubric = {
        "version": 1,
        "id": "probe",
        "dimensions": [
            {
                "id": "has_marker",
                "kind": "deterministic",
                "check": "required_regex",
                "params": {"file": "artifact", "pattern": pattern},
                "labels": ["pass", "fail"],
                "description": "Artifact mentions the marker.",
                "threshold": 1.0,
            }
        ],
    }
    path = tmp_path / "rubric.json"
    path.write_text(json.dumps(rubric), encoding="utf-8")
    return path


def test_false_pass_fails_the_verdict(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    _write_case(tmp_path, "MARKER here\n")
    rubric_path = _write_rubric(tmp_path, "MARKER")
    gold = tmp_path / "gold.jsonl"
    gold.write_text(
        json.dumps({"case_id": "c1", "root": "case", "expected": {"has_marker": "fail"}}) + "\n",
        encoding="utf-8",
    )
    code = judge_eval.main(["--rubric", str(rubric_path), "--gold", str(gold)])
    report = json.loads(capsys.readouterr().out)
    assert code == judge_eval.EXIT_FAIL
    assert report["verdict"] == "FAIL"
    assert report["dimensions"]["has_marker"]["false_pass"] == 1


def test_zero_cases_fails_closed(tmp_path: Path) -> None:
    _write_case(tmp_path, "x\n")
    rubric_path = _write_rubric(tmp_path, "MARKER")
    gold = tmp_path / "gold.jsonl"
    gold.write_text("", encoding="utf-8")
    with pytest.raises(EvalError, match="zero cases"):
        judge_eval.run_eval(rubric_path, gold)


def test_model_dimension_requires_predictor(tmp_path: Path) -> None:
    _write_case(tmp_path, "x\n")
    rubric = {
        "version": 1,
        "id": "model_probe",
        "dimensions": [
            {
                "id": "decision_quality",
                "kind": "model",
                "labels": ["pass", "fail"],
                "description": "Judge reads the decision note.",
                "threshold": 0.9,
            }
        ],
    }
    rubric_path = tmp_path / "rubric.json"
    rubric_path.write_text(json.dumps(rubric), encoding="utf-8")
    gold = tmp_path / "gold.jsonl"
    gold.write_text(
        json.dumps({"case_id": "c1", "root": "case", "expected": {"decision_quality": "pass"}})
        + "\n",
        encoding="utf-8",
    )
    with pytest.raises(EvalError, match="predictor-cmd"):
        judge_eval.run_eval(rubric_path, gold)
    report = judge_eval.run_eval(
        rubric_path,
        gold,
        predictor_cmd='python3 -c \'print("{\\"decision_quality\\": \\"pass\\"}")\'',
    )
    assert report["verdict"] == "PASS"
    assert report["predictor"]["kind"] == "command"
