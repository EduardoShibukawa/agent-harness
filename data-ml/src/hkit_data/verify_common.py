"""Shared `verify/2` report construction, schema validation, and run persistence."""

from __future__ import annotations

import json
import os
import subprocess
import time
import uuid
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from jsonschema import Draft202012Validator

from hkit_data.medallion import _contains_unredacted_secret

SCHEMA_VERSION = "verify/2"
SEVERITY_ORDER = {"info": 0, "warn": 1, "error": 2}
MAX_FINDING_MESSAGE = 1024


def schema_dir() -> Path:
    override = os.environ.get("HKIT_SCHEMA_DIR")
    if override:
        return Path(override)
    return Path(__file__).resolve().parents[3] / "schemas"


def load_schema(name: str) -> dict[str, Any]:
    return json.loads((schema_dir() / name).read_text(encoding="utf-8"))


def validate_payload(schema_name: str, payload: dict[str, Any]) -> None:
    """Fail closed on any schema violation (no suppression, no best-effort writes)."""
    Draft202012Validator(load_schema(schema_name)).validate(payload)


def utc_now() -> str:
    return datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")


def git_sha(repo: Path) -> str:
    try:
        out = subprocess.run(
            ["git", "-C", str(repo), "rev-parse", "HEAD"],
            capture_output=True,
            text=True,
            check=False,
            timeout=10,
        ).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        out = ""
    return out if len(out) >= 7 else "0000000"


def new_run_id(layer: str) -> str:
    stamp = datetime.now(UTC).strftime("%Y%m%dt%H%M%S")
    return f"{layer}-{stamp}-{uuid.uuid4().hex[:6]}"


def finding(
    rule_id: str, severity: str, message: str, location: str | None = None
) -> dict[str, str]:
    item = {
        "rule_id": rule_id,
        "severity": severity,
        "message": message[:MAX_FINDING_MESSAGE],
    }
    if location:
        item["location"] = location[:512]
    return item


def worst_severity(findings: list[dict[str, str]]) -> int:
    return max((SEVERITY_ORDER.get(f["severity"], 0) for f in findings), default=0)


def flatten_metrics(data: dict[str, Any], prefix: str = "") -> dict[str, Any]:
    """`verify/2` metrics are scalar-only; deep structures become dotted keys or JSON strings."""
    flat: dict[str, Any] = {}
    for key, value in data.items():
        name = f"{prefix}.{key}" if prefix else str(key)
        if isinstance(value, dict):
            flat.update(flatten_metrics(value, name))
        elif isinstance(value, list):
            flat[name] = json.dumps(value, separators=(",", ":"), sort_keys=True)[:2000]
        elif value is None or isinstance(value, (str, int, float, bool)):
            flat[name] = value
        else:
            flat[name] = str(value)
    return flat


def build_report(
    *,
    layer: str,
    findings: list[dict[str, str]],
    metrics: dict[str, Any],
    summary: str,
    started: float,
    repo: Path,
    artifacts: list[str] | None = None,
    verdict: str | None = None,
    run_id: str | None = None,
) -> dict[str, Any]:
    if verdict is None:
        verdict = "FAIL" if worst_severity(findings) >= SEVERITY_ORDER["error"] else "PASS"
    return {
        "schema_version": SCHEMA_VERSION,
        "run_id": run_id or new_run_id(layer),
        "git_sha": git_sha(repo),
        "layer": layer,
        "verdict": verdict,
        "summary": summary,
        "duration_ms": max(0, int((time.monotonic() - started) * 1000)),
        "findings": findings,
        "metrics": metrics,
        "artifacts": artifacts or [],
    }


def write_report(report: dict[str, Any], out: Path | None, repo: Path) -> Path:
    """Validate, write the requested artifact, and archive it under `.storage/verify/runs/`."""
    validate_payload("verify_report.schema.json", report)
    runs_dir = repo / ".storage" / "verify" / "runs"
    runs_dir.mkdir(parents=True, exist_ok=True)
    archived = runs_dir / f"{report['run_id']}.json"
    body = json.dumps(report, indent=2, sort_keys=True) + "\n"
    archived.write_text(body, encoding="utf-8")
    target = out or archived
    target.parent.mkdir(parents=True, exist_ok=True)
    if target != archived:
        target.write_text(body, encoding="utf-8")
    return target


def print_verdict(report: dict[str, Any], out: Path | None) -> None:
    """One compact line on PASS/SKIPPED; bounded JSON on FAIL (<= 4 KB)."""
    verdict = report["verdict"]
    errors = [f for f in report["findings"] if f["severity"] == "error"]
    if verdict != "FAIL":
        print(f"{verdict} [verify/2] {report['run_id']} findings={len(report['findings'])}")
        return
    payload = json.dumps(
        {"run_id": report["run_id"], "findings": errors, "summary": report["summary"]},
        separators=(",", ":"),
    )
    if len(payload.encode()) > 4096:
        payload = payload.encode()[:3800].decode("utf-8", "ignore") + "...[truncated]"
    print(f"FAIL [verify/2] {payload}")
    if out:
        print(f"report: {out}")


def exit_code(report: dict[str, Any]) -> int:
    return 1 if report["verdict"] == "FAIL" else 0


__all__ = [
    "SCHEMA_VERSION",
    "_contains_unredacted_secret",
    "build_report",
    "exit_code",
    "finding",
    "git_sha",
    "load_schema",
    "new_run_id",
    "print_verdict",
    "utc_now",
    "validate_payload",
    "write_report",
]
