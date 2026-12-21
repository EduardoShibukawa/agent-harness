"""High-risk W6.4 tests: OpenAPI contract breaks and span budget/secret leaks."""

from __future__ import annotations

import json
from copy import deepcopy
from pathlib import Path
from typing import Any

from hkit_data.verify_api import verify_api
from hkit_data.verify_common import validate_payload, write_report

CANARY = "Bearer tok_canary_abcdefgh123"


def _write(path: Path, payload: Any) -> Path:
    path.write_text(json.dumps(payload), encoding="utf-8")
    return path


def _spec() -> dict[str, Any]:
    return {
        "openapi": "3.1.0",
        "info": {"title": "demo", "version": "1"},
        "paths": {
            "/users": {
                "get": {
                    "parameters": [
                        {"name": "limit", "in": "query", "required": False, "schema": True}
                    ],
                    "responses": {
                        "200": {
                            "description": "ok",
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "object",
                                        "properties": {
                                            "id": {"type": "integer"},
                                            "name": {"type": "string"},
                                        },
                                    }
                                }
                            },
                        }
                    },
                }
            }
        },
    }


def _run(tmp_path: Path, baseline: Any, candidate: Any) -> dict[str, Any]:
    report = verify_api(
        repo=tmp_path,
        openapi_baseline=_write(tmp_path / "spec-base.json", baseline),
        openapi_candidate=_write(tmp_path / "spec-cand.json", candidate),
    )
    validate_payload("verify_report.schema.json", report)
    target = write_report(report, tmp_path / "report.json", tmp_path)
    assert target.exists()
    return report


def _rules(report: dict[str, Any]) -> set[str]:
    return {f["rule_id"] for f in report["findings"]}


# SPEC-H66:AC-5 — API contract negative cases fail closed with schema-checked reports.
def test_removed_operation_fails(tmp_path: Path) -> None:
    report = _run(tmp_path, _spec(), {"openapi": "3.1.0", "paths": {}})
    assert report["verdict"] == "FAIL"
    assert "HG-API-ROUTE-REMOVED" in _rules(report)


def test_new_required_query_param_fails(tmp_path: Path) -> None:
    candidate = deepcopy(_spec())
    candidate["paths"]["/users"]["get"]["parameters"].append(
        {"name": "cursor", "in": "query", "required": True, "schema": {"type": "string"}}
    )
    report = _run(tmp_path, _spec(), candidate)
    assert report["verdict"] == "FAIL"
    assert "HG-API-REQUIRED-PARAM" in _rules(report)


def test_removed_response_property_fails(tmp_path: Path) -> None:
    candidate = deepcopy(_spec())
    del candidate["paths"]["/users"]["get"]["responses"]["200"]["content"]["application/json"][
        "schema"
    ]["properties"]["name"]
    report = _run(tmp_path, _spec(), candidate)
    assert report["verdict"] == "FAIL"
    assert "HG-API-RESPONSE-FIELD" in _rules(report)


def test_response_type_change_fails(tmp_path: Path) -> None:
    candidate = deepcopy(_spec())
    candidate["paths"]["/users"]["get"]["responses"]["200"]["content"]["application/json"][
        "schema"
    ]["properties"]["id"] = {"type": "string"}
    report = _run(tmp_path, _spec(), candidate)
    assert report["verdict"] == "FAIL"
    assert "HG-API-TYPE" in _rules(report)


# SPEC-H66:AC-2 — API contract recipe: OpenAPI diff, span budget, secret leak.
def test_identical_spec_passes(tmp_path: Path) -> None:
    report = _run(tmp_path, _spec(), deepcopy(_spec()))
    assert report["verdict"] == "PASS"
    assert report["findings"] == []


def _span(name: str, duration_us: int, parent: str = "", **attributes: Any) -> dict[str, Any]:
    span: dict[str, Any] = {"name": name, "parentSpanId": parent, "durationUs": duration_us}
    if attributes:
        span["attributes"] = attributes
    return span


def _trace(child_count: int, duration_us: int) -> dict[str, Any]:
    spans = [_span("GET /checkout", duration_us)]
    spans.extend(_span(f"db.query.{i}", duration_us, parent="root") for i in range(child_count))
    return {"spans": spans}


def _run_spans(tmp_path: Path, baseline: Any, candidate: Any) -> dict[str, Any]:
    report = verify_api(
        repo=tmp_path,
        spans_baseline=_write(tmp_path / "spans-base.json", baseline),
        spans_candidate=_write(tmp_path / "spans-cand.json", candidate),
    )
    validate_payload("verify_report.schema.json", report)
    target = write_report(report, tmp_path / "report.json", tmp_path)
    assert target.exists()
    return report


def test_stable_spans_pass(tmp_path: Path) -> None:
    report = _run_spans(tmp_path, _trace(4, 40_000), _trace(4, 40_000))
    assert report["verdict"] == "PASS"
    assert report["findings"] == []


def test_span_secret_leak_fails(tmp_path: Path) -> None:
    candidate = _trace(4, 40_000)
    candidate["spans"][1]["attributes"] = {"Authorization": CANARY}
    report = _run_spans(tmp_path, _trace(4, 40_000), candidate)
    assert report["verdict"] == "FAIL"
    assert "HG-API-SECRET-LEAK" in _rules(report)
    assert CANARY not in json.dumps(report)


def test_child_span_growth_fails(tmp_path: Path) -> None:
    report = _run_spans(tmp_path, _trace(4, 40_000), _trace(6, 40_000))
    assert report["verdict"] == "FAIL"
    assert "HG-API-N-PLUS-1" in _rules(report)
    assert "HG-API-P95-REGRESSION" not in _rules(report)


def _jaeger_trace(duration_us: int) -> dict[str, Any]:
    spans: list[dict[str, Any]] = [
        {"operationName": "root", "spanID": "a0000001", "duration": duration_us, "tags": []}
    ]
    spans.extend(
        {
            "operationName": f"child.{i}",
            "spanID": f"c000000{i}",
            "duration": duration_us,
            "references": [{"refType": "CHILD_OF", "spanID": "a0000001"}],
        }
        for i in range(4)
    )
    return {"data": [{"traceID": "trace-1", "spans": spans}]}


def test_p95_regression_jaeger_fails(tmp_path: Path) -> None:
    report = _run_spans(tmp_path, _jaeger_trace(100_000), _jaeger_trace(400_000))
    assert report["verdict"] == "FAIL"
    assert "HG-API-P95-REGRESSION" in _rules(report)
    assert report["metrics"]["baseline_p95_ms"] == 100.0
    assert report["metrics"]["candidate_p95_ms"] == 400.0
    assert report["metrics"]["baseline_spans"] == 5
    assert "HG-API-N-PLUS-1" not in _rules(report)
