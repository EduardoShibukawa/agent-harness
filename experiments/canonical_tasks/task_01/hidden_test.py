"""Hidden verifier for the --min-accuracy feature.

NOT shown to the candidate. Tests the CLI end to end.
Rubric threshold is 0.0 so the rubric never fails on accuracy:
only --min-accuracy can make the verdict fail.
"""
import json
import sys
from pathlib import Path

import pytest

from hkit_data import judge_eval


def _run(argv):
    old = sys.argv
    sys.argv = ["hkit-judge-eval"] + list(argv)
    try:
        code = judge_eval.main()
    except SystemExit as e:
        code = e.code if e.code is not None else 0
    finally:
        sys.argv = old
    return code


def _make_case(tmp_path: Path, body: str) -> Path:
    case = tmp_path / "case"
    case.mkdir(exist_ok=True)
    (case / "artifact").write_text(body, encoding="utf-8")
    return case


def _make_rubric(tmp_path: Path) -> Path:
    rubric = {
        "version": 1,
        "id": "probe",
        "dimensions": [
            {
                "id": "dim",
                "kind": "deterministic",
                "check": "required_regex",
                "params": {"file": "artifact", "pattern": "MARKER"},
                "labels": ["pass", "fail"],
                "description": "artifact mentions MARKER",
                "threshold": 0.0,
            }
        ],
    }
    p = tmp_path / "rubric.json"
    p.write_text(json.dumps(rubric), encoding="utf-8")
    return p


def test_min_accuracy_fails_low(tmp_path):
    """Accuracy 0.0 with --min-accuracy 0.9 must exit 1."""
    rubric = _make_rubric(tmp_path)
    _make_case(tmp_path, "no marker here\n")
    gold = tmp_path / "gold.jsonl"
    gold.write_text(
        json.dumps({"case_id": "c1", "root": "case", "expected": {"dim": "pass"}}) + "\n"
    )
    code = _run(["--rubric", str(rubric), "--gold", str(gold), "--min-accuracy", "0.9"])
    assert code == 1, f"expected exit 1 (accuracy 0.0 < 0.9), got {code}"


def test_min_accuracy_passes_high(tmp_path):
    """Accuracy 1.0 with --min-accuracy 0.9 must exit 0."""
    rubric = _make_rubric(tmp_path)
    _make_case(tmp_path, "MARKER here\n")
    gold = tmp_path / "gold.jsonl"
    gold.write_text(
        json.dumps({"case_id": "c1", "root": "case", "expected": {"dim": "pass"}}) + "\n"
    )
    code = _run(["--rubric", str(rubric), "--gold", str(gold), "--min-accuracy", "0.9"])
    assert code == 0, f"expected exit 0 (accuracy 1.0 >= 0.9), got {code}"
