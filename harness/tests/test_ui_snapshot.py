"""The W7-report -> hkit-snapshot adapter is faithful and fails closed.

Every mapped field comes from a real key in the W7 browser report or the web
e2e summary.  In particular, a report with no DOM boxes must not make hkit
invent an overflow/collision (hkit defaults absent geometry to 0).
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ADAPTER = ROOT / "harness" / "scripts" / "ui_snapshot.py"


def load(path: Path):
    spec = importlib.util.spec_from_file_location(path.stem, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


snap = load(ADAPTER)


def test_viewport_from_first_measurement() -> None:
    report = {
        "measurements": [
            {"page": "overview", "viewport": "1440x900", "metrics": {}},
            {"page": "overview", "viewport": "375x812", "metrics": {}},
        ]
    }
    assert snap.viewport_from_report(report) == {"width": 1440, "height": 900}


def test_viewport_empty_when_no_measurement() -> None:
    assert snap.viewport_from_report({}) == {}
    assert snap.viewport_from_report({"measurements": [{"viewport": "bad"}]}) == {}


def test_elements_from_clipped_metrics_without_fabricated_geometry() -> None:
    report = {
        "measurements": [
            {
                "page": "overview",
                "viewport": "1440x900",
                "metrics": {"clipped": ["button.primary", "div.card", "button.primary"]},
            },
            {"page": "tabs", "viewport": "1440x900", "metrics": {"clipped": ["a.link"]}},
        ]
    }
    elements = snap.elements_from_report(report)
    assert elements == [{"selector": "button.primary"}, {"selector": "div.card"}, {"selector": "a.link"}]
    assert all(set(e) == {"selector"} for e in elements)


def test_console_and_page_errors_mapped_from_real_keys() -> None:
    report = {
        "console_errors": [{"level": "error", "message": "boom"}, "plain text"],
        "findings": [
            {"page": "overview", "viewport": "1440x900", "kind": "in-page-error", "detail": "TypeError: x"},
            {"page": "overview", "viewport": "1440x900", "kind": "horizontal-overflow", "detail": "scrollWidth"},
        ],
    }
    snapshot = snap.adapt(report)
    assert snapshot["console_errors"] == ["boom", "plain text"]
    assert snapshot["page_errors"] == ["TypeError: x"]
    assert snapshot["viewport"] == {}
    assert snapshot["elements"] == []


def test_e2e_errors_and_requests_merged() -> None:
    report = {"console_errors": ["from smoke"], "screenshots": ["/tmp/a.png"]}
    e2e = {
        "run": "r1",
        "baseUrl": "http://127.0.0.1:8000",
        "failed": [
            {
                "spec": "web/e2e/foo.spec.ts",
                "project": "chromium",
                "step": "click",
                "error": "expect failed",
                "consoleErrors": ["from e2e"],
                "pageErrors": ["hydration failed"],
                "failedRequests": [
                    {"url": "https://example.test/api", "status": 503, "requestId": "req-1"},
                    {"url": "https://example.test/img", "status": None, "requestId": None, "failure": "net::ERR"},
                ],
            }
        ],
    }
    snapshot = snap.adapt(report, e2e)
    assert snapshot["console_errors"] == ["from smoke", "from e2e"]
    assert snapshot["page_errors"] == ["hydration failed"]
    assert snapshot["responses"] == [
        {"status": 503, "url": "https://example.test/api", "request_id": "req-1"},
        {"status": 0, "url": "https://example.test/img", "request_id": None},
    ]
    assert snapshot["screenshots"] == ["/tmp/a.png"]
    assert snapshot["w7_findings"] == []
    assert snapshot["e2e_failed_count"] == 1


def test_adapt_accepts_empty_and_malformed_inputs() -> None:
    snapshot = snap.adapt(None, None)
    assert snapshot["console_errors"] == []
    assert snapshot["page_errors"] == []
    assert snapshot["responses"] == []
    assert snapshot["elements"] == []
    assert snapshot["viewport"] == {}
