"""Hidden verifier for task_01: --min-accuracy flag."""
import json
import sys
from pathlib import Path

import pytest

from hkit_data import judge_eval


def _invoke(argv):
    saved = sys.argv
    sys.argv = ["hkit-judge-eval"] + list(argv)
    try:
        result = judge_eval.main()
    except SystemExit as exc:
        result = exc.code if exc.code is not None else 0
    finally:
        sys.argv = saved
    return result


def _case(tmp_path, body):
    d = tmp_path / "case"
    d.mkdir(exist_ok=True)
    (d / "artifact").write_text(body, encoding="utf-8")
    return d


def _rubric(tmp_path):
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
    rubric = _rubric(tmp_path)
    _case(tmp_path, "no marker here\n")
    gold = tmp_path / "gold.jsonl"
    gold.write_text(json.dumps({"case_id": "c1", "root": "case", "expected": {"dim": "pass"}}) + "\n")
    code = _invoke(["--rubric", str(rubric), "--gold", str(gold), "--min-accuracy", "0.9"])
    assert code == 1, f"expected exit 1, got {code}"


def test_min_accuracy_passes_high(tmp_path):
    rubric = _rubric(tmp_path)
    _case(tmp_path, "MARKER here\n")
    gold = tmp_path / "gold.jsonl"
    gold.write_text(json.dumps({"case_id": "c1", "root": "case", "expected": {"dim": "pass"}}) + "\n")
    code = _invoke(["--rubric", str(rubric), "--gold", str(gold), "--min-accuracy", "0.9"])
    assert code == 0, f"expected exit 0, got {code}"