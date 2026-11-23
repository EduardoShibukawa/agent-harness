"""Adapt the W7 structured UI report into an hkit ``verify --ui`` snapshot.

The browser verifier (``harness/scripts/ui_smoke.py`` via ``verify.py --json-out``)
and the web e2e harness (``web/e2e/helpers.ts``) already produce structured JSON:
console/page errors, measured viewports, findings and screenshots.  hkit's
``verify_ui`` (``hkit_data.verify_ui``) expects a different, smaller shape.  This
module is the *only* bridge between them; it never re-runs the browser and never
invents data that neither source reported.

Mapping (all source keys are real, no ``layout_boxes`` placeholder):

  * ``measurements[].viewport`` ("1440x900") -> ``viewport`` {width,height}.
    hkit L0/L1 measures one viewport, so the first measured viewport wins.
  * ``measurements[].metrics.clipped`` (selector strings) -> ``elements`` with a
    ``selector`` and no geometry.  hkit defaults missing x/y/width/height to 0,
    so no overflow/collision is fabricated from a report that carries no boxes.
  * ``console_errors`` -> ``console_errors`` (rendered as text; hkit counts them).
  * findings of kind ``in-page-error`` -> ``page_errors`` (real JS errors).
  * e2e ``failed[].consoleErrors`` / ``pageErrors`` -> the same two lists.
  * e2e ``failed[].failedRequests`` -> ``responses`` [{status,url,request_id}];
    hkit's HTTP-5xx rule only flags status >= 500, so 4xx/network failures are
    passed through without being promoted to a 5xx.
  * ``screenshots`` and all W7 ``findings`` are preserved as metadata for
    traceability (hkit ignores unknown snapshot keys).

Nothing here writes to disk except the CLI ``--out`` path; it never imports
``src/`` or touches ``data/``/``.storage/``.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from typing import Any

_VIEWPORT_RE = re.compile(r"^(\d+)x(\d+)$")


def _as_text(entry: Any) -> str:
    """Render one error/entry as text without losing the underlying message."""
    if isinstance(entry, str):
        return entry
    if isinstance(entry, dict):
        for key in ("message", "text", "error", "detail", "type", "level"):
            value = entry.get(key)
            if isinstance(value, str) and value:
                return value
    return json.dumps(entry, ensure_ascii=False, sort_keys=True)


def viewport_from_report(report: dict[str, Any]) -> dict[str, int]:
    """First ``measurements[].viewport`` of the form WIDTHxHEIGHT, as ints."""
    for measurement in report.get("measurements") or []:
        if not isinstance(measurement, dict):
            continue
        match = _VIEWPORT_RE.match(str(measurement.get("viewport") or "").strip())
        if match:
            return {"width": int(match.group(1)), "height": int(match.group(2))}
    return {}


def elements_from_report(report: dict[str, Any]) -> list[dict[str, str]]:
    """Selectors the W7 report says were clipped at the right edge.

    No x/y/width/height are emitted: the W7 report has no DOM boxes, and hkit
    treats missing geometry as (0,0,0,0) so it cannot invent an overflow.
    """
    selectors: list[str] = []
    seen: set[str] = set()
    for measurement in report.get("measurements") or []:
        if not isinstance(measurement, dict):
            continue
        metrics = measurement.get("metrics") or {}
        if not isinstance(metrics, dict):
            continue
        for clipped in metrics.get("clipped") or []:
            selector = str(clipped).strip()
            if selector and selector not in seen:
                seen.add(selector)
                selectors.append(selector)
    return [{"selector": selector} for selector in selectors]


def responses_from_e2e(e2e: dict[str, Any] | None) -> list[dict[str, Any]]:
    """Map e2e ``failed[].failedRequests`` into hkit ``responses`` entries."""
    responses: list[dict[str, Any]] = []
    if not e2e:
        return responses
    for failure in e2e.get("failed") or []:
        if not isinstance(failure, dict):
            continue
        for request in failure.get("failedRequests") or []:
            if not isinstance(request, dict):
                continue
            status = request.get("status")
            responses.append(
                {
                    "status": status if isinstance(status, int) else 0,
                    "url": str(request.get("url") or ""),
                    "request_id": request.get("requestId"),
                }
            )
    return responses


def adapt(report: dict[str, Any], e2e_summary: dict[str, Any] | None = None) -> dict[str, Any]:
    """Build an hkit ``verify --ui --snapshot`` document from W7 report + e2e summary.

    ``report`` is the JSON written by ``verify.py --browser --json-out``.
    ``e2e_summary`` is ``.storage/e2e-ui/<run>/summary.json`` (optional).
    """
    report = report if isinstance(report, dict) else {}
    e2e = e2e_summary if isinstance(e2e_summary, dict) else None

    console_errors = [_as_text(e) for e in report.get("console_errors") or []]
    page_errors: list[str] = []
    for finding in report.get("findings") or []:
        if isinstance(finding, dict) and finding.get("kind") == "in-page-error":
            page_errors.append(_as_text(finding.get("detail")))

    if e2e:
        for failure in e2e.get("failed") or []:
            if not isinstance(failure, dict):
                continue
            console_errors.extend(_as_text(e) for e in failure.get("consoleErrors") or [])
            page_errors.extend(_as_text(e) for e in failure.get("pageErrors") or [])

    return {
        "viewport": viewport_from_report(report),
        "elements": elements_from_report(report),
        "console_errors": console_errors,
        "page_errors": page_errors,
        "responses": responses_from_e2e(e2e),
        "axe_violations": [],  # neither source collects axe results
        "screenshots": [str(s) for s in report.get("screenshots") or []],
        # Traceability only; hkit ignores unknown keys in analyze_structure.
        "w7_findings": report.get("findings") or [],
        "w7_feature": report.get("feature"),
        "e2e_failed_count": len((e2e or {}).get("failed") or []),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Adapt a W7 UI report into an hkit UI snapshot.")
    parser.add_argument("--report", type=Path, required=True, help="verify.py --json-out report")
    parser.add_argument("--e2e", type=Path, default=None, help="e2e summary.json (optional)")
    parser.add_argument("--out", type=Path, default=None, help="output snapshot JSON (default stdout)")
    args = parser.parse_args(argv)

    report = json.loads(args.report.read_text(encoding="utf-8"))
    e2e = json.loads(args.e2e.read_text(encoding="utf-8")) if args.e2e else None
    snapshot = adapt(report, e2e)
    payload = json.dumps(snapshot, indent=2, ensure_ascii=False) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(payload, encoding="utf-8")
    else:
        sys.stdout.write(payload)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
