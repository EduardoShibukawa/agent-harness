"""The hkit verify/2 UI gate is fail-closed."""

from __future__ import annotations

import importlib.util
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
GATE = ROOT / "harness" / "scripts" / "check_ui_verdict.py"


def load(path: Path):
    spec = importlib.util.spec_from_file_location(path.stem, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


gate = load(GATE)


def passing(**overrides):
    report = {
        "layer": "ui",
        "schema_version": "verify/2",
        "git_sha": "abc123",
        "verdict": "PASS",
        "findings": [],
        "summary": "UI verify: findings=0",
    }
    report.update(overrides)
    return report


def test_accepts_clean_pass() -> None:
    assert gate.check(passing(), expect_sha="abc123") == []


def test_rejects_fail_verdict() -> None:
    assert any("verdict" in p for p in gate.check(passing(verdict="FAIL")))


def test_rejects_error_finding() -> None:
    report = passing(findings=[{"rule_id": "HG-UI-CONSOLE", "severity": "error", "message": "boom"}])
    assert any("HG-UI-CONSOLE" in p for p in gate.check(report))


def test_ignores_non_error_findings() -> None:
    report = passing(findings=[{"rule_id": "HG-UI-X", "severity": "warning"}])
    assert gate.check(report) == []


def test_rejects_stale_sha() -> None:
    assert any("stale" in p for p in gate.check(passing(), expect_sha="different"))


def test_rejects_wrong_layer_or_schema() -> None:
    assert any("layer" in p for p in gate.check(passing(layer="etl")))
    assert any("schema_version" in p for p in gate.check(passing(schema_version="bogus")))
