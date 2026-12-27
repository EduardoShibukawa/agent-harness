"""Judge evals: measure a judge against a gold set before it may gate anything.

A judge without a gold set is an opinion with a cost. This module loads a rubric
(dimensions as data), a gold set (hand-labelled cases), predicts each case with
the rubric's deterministic checks and/or an external predictor command, and
reports per-dimension agreement. Fail-closed: no cases, unknown dimension or a
missing prediction is an input error (exit 2); agreement below the dimension
threshold is a verdict FAIL (exit 1).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any

import jsonschema

from hkit_data.verify_common import load_schema

RUBRIC_SCHEMA = "judge_rubric.schema.json"
REPORT_SCHEMA = "judge_eval.schema.json"
BINARY_LABELS = ["pass", "fail"]
PREDICTOR_TIMEOUT = 120
MAX_CASES = 500
EXIT_PASS, EXIT_FAIL, EXIT_INPUT = 0, 1, 2


class EvalError(Exception):
    """Invalid rubric, gold set, or prediction (fail-closed input error)."""


# --- deterministic checks (named, no shell, no network) ---------------------


def _check_max_lines(root: Path, params: dict[str, Any]) -> str:
    """Count raw lines of the single file in ``params['file']`` against a limit."""
    target, limit = _target(root, params), _int_param(params, "limit")
    lines = target.read_text(encoding="utf-8", errors="replace").count("\n")
    return "pass" if lines <= limit else "fail"


def _check_forbidden_regex(root: Path, params: dict[str, Any]) -> str:
    """Fail when ``params['pattern']`` matches the case file."""
    text = _target(root, params).read_text(encoding="utf-8", errors="replace")
    if not re.search(str(params["pattern"]), text):
        return "pass"
    return "fail"


def _check_required_regex(root: Path, params: dict[str, Any]) -> str:
    """Pass only when ``params['pattern']`` matches the case file."""
    text = _target(root, params).read_text(encoding="utf-8", errors="replace")
    return "pass" if re.search(str(params["pattern"]), text) else "fail"


CHECKS: dict[str, Callable[[Path, dict[str, Any]], str]] = {
    "max_lines": _check_max_lines,
    "forbidden_regex": _check_forbidden_regex,
    "required_regex": _check_required_regex,
}


def _int_param(params: dict[str, Any], key: str) -> int:
    value = params.get(key)
    if not isinstance(value, int) or isinstance(value, bool):
        raise EvalError(f"check param {key!r} must be an integer")
    return value


def _target(root: Path, params: dict[str, Any]) -> Path:
    """Resolve ``params['file']`` inside ``root`` and refuse path traversal."""
    name = params.get("file", "artifact")
    if not isinstance(name, str) or not name:
        raise EvalError("check param 'file' must be a non-empty string")
    path = (root / name).resolve()
    if root.resolve() not in path.parents or not path.is_file():
        raise EvalError(f"case file not found inside case root: {name}")
    return path


# --- rubric and gold loading -------------------------------------------------


def load_rubric(path: Path) -> dict[str, Any]:
    """Load and validate a rubric; deterministic dimensions use pass/fail only."""
    try:
        rubric = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise EvalError(f"cannot read rubric {path}: {exc}") from exc
    try:
        jsonschema.Draft202012Validator(load_schema(RUBRIC_SCHEMA)).validate(rubric)
    except jsonschema.ValidationError as exc:
        where = ".".join(str(p) for p in exc.absolute_path) or "<root>"
        raise EvalError(f"invalid rubric at {where}: {exc.message}") from exc
    seen: set[str] = set()
    for dim in rubric["dimensions"]:
        if dim["id"] in seen:
            raise EvalError(f"duplicate dimension id: {dim['id']}")
        seen.add(dim["id"])
        if dim["kind"] == "deterministic":
            if dim["labels"] != BINARY_LABELS:
                raise EvalError(f"dimension {dim['id']}: deterministic labels must be pass/fail")
            if dim["check"] not in CHECKS:
                raise EvalError(f"dimension {dim['id']}: unknown check {dim['check']!r}")
    return rubric


def rubric_sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()[:12]


def load_gold(path: Path, rubric: dict[str, Any]) -> list[dict[str, Any]]:
    """Load the JSONL gold set and check every case covers every dimension."""
    dims = {dim["id"]: dim for dim in rubric["dimensions"]}
    try:
        raw = path.read_text(encoding="utf-8")
    except OSError as exc:
        raise EvalError(f"cannot read gold set {path}: {exc}") from exc
    cases: list[dict[str, Any]] = []
    ids: set[str] = set()
    for lineno, line in enumerate(raw.splitlines(), start=1):
        if not line.strip():
            continue
        try:
            case = json.loads(line)
        except ValueError as exc:
            raise EvalError(f"gold line {lineno}: invalid JSON: {exc}") from exc
        case_id = case.get("case_id")
        if not isinstance(case_id, str) or not case_id:
            raise EvalError(f"gold line {lineno}: missing case_id")
        if case_id in ids:
            raise EvalError(f"gold line {lineno}: duplicate case_id {case_id}")
        ids.add(case_id)
        expected = case.get("expected")
        if not isinstance(expected, dict):
            raise EvalError(f"gold case {case_id}: 'expected' must be an object")
        if set(expected) != set(dims):
            raise EvalError(f"gold case {case_id}: expected labels must cover every dimension")
        for dim_id, label in expected.items():
            if label not in dims[dim_id]["labels"]:
                raise EvalError(f"gold case {case_id}: label {label!r} not in {dim_id}")
        root = case.get("root")
        if not isinstance(root, str) or not root:
            raise EvalError(f"gold case {case_id}: missing root directory")
        cases.append(
            {
                "case_id": case_id,
                "root": (path.parent / root).resolve(),
                "expected": expected,
            }
        )
    if not cases:
        raise EvalError("gold set has zero cases (fail-closed)")
    if len(cases) > MAX_CASES:
        raise EvalError(f"gold set exceeds {MAX_CASES} cases")
    return cases


# --- prediction ---------------------------------------------------------------


def _command_predictor(cmd: str, dims: list[str]) -> Callable[[dict[str, Any]], dict[str, str]]:
    """Run an external predictor once per case; it prints {dim: label} JSON."""

    def predict(case: dict[str, Any]) -> dict[str, str]:
        try:
            done = subprocess.run(
                cmd,
                shell=True,
                cwd=case["root"],
                capture_output=True,
                text=True,
                check=False,
                timeout=PREDICTOR_TIMEOUT,
            )
            payload = json.loads(done.stdout)
        except (OSError, subprocess.SubprocessError, ValueError) as exc:
            raise EvalError(f"predictor failed on {case['case_id']}: {exc}") from exc
        if not isinstance(payload, dict):
            raise EvalError(f"predictor output for {case['case_id']} must be an object")
        missing = [dim for dim in dims if dim not in payload]
        if missing:
            raise EvalError(f"predictor missing dimensions on {case['case_id']}: {missing}")
        return {dim: str(payload[dim]) for dim in dims}

    return predict


def predict_case(
    case: dict[str, Any],
    rubric: dict[str, Any],
    command_predictor: Callable[[dict[str, Any]], dict[str, str]] | None,
) -> dict[str, str]:
    """Predict one case: deterministic checks run here, model dims use the command."""
    out: dict[str, str] = {}
    for dim in rubric["dimensions"]:
        if dim["kind"] == "deterministic":
            try:
                out[dim["id"]] = CHECKS[dim["check"]](case["root"], dim.get("params") or {})
            except EvalError:
                raise
            except (OSError, re.error) as exc:
                raise EvalError(f"check {dim['check']} failed on {case['case_id']}: {exc}") from exc
        else:
            if command_predictor is None:
                raise EvalError(
                    f"dimension {dim['id']} is kind=model; pass --predictor-cmd to evaluate it"
                )
            out[dim["id"]] = command_predictor(case)[dim["id"]]
        if out[dim["id"]] not in dim["labels"]:
            raise EvalError(
                f"case {case['case_id']} dimension {dim['id']}: "
                f"prediction {out[dim['id']]!r} not in {dim['labels']}"
            )
    return out


# --- metrics ------------------------------------------------------------------


def _kappa(pairs: list[tuple[str, str]]) -> float | None:
    """Cohen's kappa over binary pass/fail labels; None for non-binary dimensions."""
    labels = {label for pair in pairs for label in pair}
    if not labels <= set(BINARY_LABELS):
        return None
    n = len(pairs)
    observed = sum(1 for expected, got in pairs if expected == got) / n
    exp_pass = sum(1 for expected, _ in pairs if expected == "pass") / n
    got_pass = sum(1 for _, got in pairs if got == "pass") / n
    expected_agree = exp_pass * got_pass + (1 - exp_pass) * (1 - got_pass)
    if expected_agree >= 1.0:
        return 1.0 if observed == 1.0 else 0.0
    return round((observed - expected_agree) / (1 - expected_agree), 4)


def _dimension_report(dim: dict[str, Any], predictions: list[tuple[str, str]]) -> dict[str, Any]:
    total = len(predictions)
    exact = sum(1 for expected, got in predictions if expected == got)
    accuracy = round(exact / total, 4)
    binary = set(dim["labels"]) == set(BINARY_LABELS)
    false_pass = sum(1 for expected, got in predictions if expected == "fail" and got == "pass")
    false_block = sum(1 for expected, got in predictions if expected == "pass" and got == "fail")
    status = "PASS" if accuracy >= float(dim["threshold"]) else "FAIL"
    return {
        "kind": dim["kind"],
        "cases": total,
        "accuracy": accuracy,
        "false_pass": false_pass if binary else 0,
        "false_block": false_block if binary else 0,
        "kappa": _kappa(predictions),
        "threshold": float(dim["threshold"]),
        "status": status,
    }


def evaluate(
    rubric: dict[str, Any],
    gold: list[dict[str, Any]],
    command_predictor: Callable[[dict[str, Any]], dict[str, str]] | None = None,
) -> dict[str, Any]:
    """Return a validated-shaped eval report; FAIL when any dimension misses its threshold."""
    per_dim: dict[str, list[tuple[str, str]]] = {dim["id"]: [] for dim in rubric["dimensions"]}
    for case in gold:
        predicted = predict_case(case, rubric, command_predictor)
        for dim in rubric["dimensions"]:
            per_dim[dim["id"]].append((case["expected"][dim["id"]], predicted[dim["id"]]))
    dimensions = {
        dim["id"]: _dimension_report(dim, per_dim[dim["id"]]) for dim in rubric["dimensions"]
    }
    failed = [dim_id for dim_id, report in dimensions.items() if report["status"] == "FAIL"]
    predictor: dict[str, Any] = {
        "kind": "command" if command_predictor else "deterministic",
    }
    if command_predictor:
        predictor["cmd"] = getattr(command_predictor, "cmd", "external")
    return {
        "schema_version": "judge_eval/1",
        "rubric_id": rubric["id"],
        "rubric_sha": "0" * 12,
        "predictor": predictor,
        "cases": len(gold),
        "verdict": "FAIL" if failed else "PASS",
        "failed_dimensions": failed,
        "dimensions": dimensions,
    }


def validate_report(report: dict[str, Any]) -> None:
    try:
        jsonschema.Draft202012Validator(load_schema(REPORT_SCHEMA)).validate(report)
    except jsonschema.ValidationError as exc:
        where = ".".join(str(p) for p in exc.absolute_path) or "<root>"
        raise EvalError(f"invalid judge eval report at {where}: {exc.message}") from exc


# --- CLI ----------------------------------------------------------------------


def run_eval(
    rubric_path: Path, gold_path: Path, *, predictor_cmd: str | None = None
) -> dict[str, Any]:
    """Load inputs, evaluate, and return the validated report."""
    rubric = load_rubric(rubric_path)
    gold = load_gold(gold_path, rubric)
    model_dims = [dim["id"] for dim in rubric["dimensions"] if dim["kind"] == "model"]
    predictor: Callable[[dict[str, Any]], dict[str, str]] | None = None
    if predictor_cmd:
        predictor = _command_predictor(predictor_cmd, model_dims or [])
        predictor.cmd = predictor_cmd  # type: ignore[attr-defined]
    elif model_dims:
        raise EvalError(f"dimensions {model_dims} are kind=model; pass --predictor-cmd")
    report = evaluate(rubric, gold, predictor)
    report["rubric_sha"] = rubric_sha(rubric_path)
    validate_report(report)
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="hkit judge eval: measure a judge on a gold set")
    parser.add_argument("--rubric", type=Path, required=True, help="rubric.json path")
    parser.add_argument("--gold", type=Path, required=True, help="gold.jsonl path")
    parser.add_argument("--out", type=Path, help="report path (default .storage/judge)")
    parser.add_argument("--predictor-cmd", default=None, help="external predictor for model dims")
    args = parser.parse_args(argv)
    try:
        report = run_eval(args.rubric, args.gold, predictor_cmd=args.predictor_cmd)
    except EvalError as exc:
        print(f"hkit-judge-eval: {exc}", file=sys.stderr)
        return EXIT_INPUT
    target = args.out or Path(".storage/judge") / f"eval_{report['rubric_id']}.json"
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return EXIT_PASS if report["verdict"] == "PASS" else EXIT_FAIL


if __name__ == "__main__":
    raise SystemExit(main())
