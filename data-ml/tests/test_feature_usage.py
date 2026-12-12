"""SPEC-H37 AC-3 — read-only clean usage miner, signature-only contamination filter."""

from __future__ import annotations

import json
import random
from pathlib import Path

from jsonschema import Draft202012Validator

from hkit_data.feature_usage import collect_usage, main

_REPO = Path(__file__).resolve().parents[2]
_CATALOG = _REPO / "crates/hkit-core/src/feature_catalog.json"
_SCHEMA = _REPO / "schemas/feature_catalog.schema.json"
_ROOT = "/repo/main"


def _ev(
    ts: str,
    rule: str,
    decision: str = "deny",
    *,
    host: str = "auto",
    root: str = _ROOT,
    trace: str | None = None,
    preview: object | None = None,
) -> str:
    rec = {
        "timestamp_utc": ts,
        "phase": "pre",
        "tool_name": "Bash",
        "decision": decision,
        "rule_id": rule,
        "reason": "gate",
        "host": host,
        "repo_root": root,
        "payload_preview": preview,
        "trace_id": trace,
    }
    return json.dumps(rec, sort_keys=True)


def _write(path: Path, lines: list[str]) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path


def _assert_conservation(t: dict[str, int]) -> None:
    parts = ("malformed", "duplicates", "dropped_after_before", "excluded_test", "cleaned")
    assert t["lines_read"] == sum(t[part] for part in parts)


# SPEC-H37:AC-1 — the catalog validates against its Draft 2020-12 schema.
def test_catalog_validates_and_derived_map(tmp_path: Path) -> None:
    catalog = json.loads(_CATALOG.read_text(encoding="utf-8"))
    schema = json.loads(_SCHEMA.read_text(encoding="utf-8"))
    Draft202012Validator(schema).validate(catalog)
    assert catalog["derived_prefixes"]["HG-COMMIT"] == "HG-STOP"
    assert "HG-PRE-OK" in catalog["informational"]


def test_signature_a_boundary(tmp_path: Path) -> None:
    repo = tmp_path / "repo"
    lines = [
        _ev("2026-11-23T01:30:04+00:00", "HG-NO-VERIFY-BYPASS"),
        _ev("2026-11-23T01:30:03.5+00:00", "HG-PRE-OK", "allow"),
        _ev("2026-11-23T01:30:03.7+00:00", "HG-POST-RESET", "allow"),
        _ev("2026-11-23T02:00:00+00:00", "HG-STOP-STALE-TREE", preview={"cmd": "ls"}),
        _ev("2026-11-27T01:30:04+00:00", "HG-NO-VERIFY-BYPASS"),
        _ev("2026-11-24T01:30:04+00:00", "HG-NO-VERIFY-BYPASS"),
        _ev("2026-11-24T01:30:02.5+00:00", "HG-PRE-OK", "allow"),
        _ev("2026-11-25T01:30:04+00:00", "HG-NO-VERIFY-BYPASS"),
        _ev("2026-11-25T01:30:03.8+00:00", "HG-PRE-OK", "allow", host="antigravity"),
    ]
    _write(repo / ".storage/harness/hook_events.jsonl", lines)
    r = collect_usage(repo, catalog=_CATALOG)
    ex = r["excluded_test_events"]
    assert ex["total"] == 5
    assert ex["by_signature"] == {"a": 5, "b": 0}
    assert ex["by_rule"] == {"HG-NO-VERIFY-BYPASS": 3, "HG-PRE-OK": 1, "HG-POST-RESET": 1}
    assert r["rules"]["HG-STOP-STALE-TREE"]["deny"] == 1
    assert r["rules"]["HG-NO-VERIFY-BYPASS"]["deny"] == 1  # post-cut survives
    assert r["rules"]["HG-PRE-OK"]["allow"] == 2  # 1.5 s gap + other host survive


def test_signature_b_temp_root_trace(tmp_path: Path) -> None:
    repo = tmp_path / "repo"
    lines = [
        _ev("2026-11-23T01:00:00+00:00", "HG-STOP-OK", "allow", root="/tmp/pytest-1/x"),
        _ev(
            "2026-11-23T01:01:00+00:00",
            "HG-BRONZE-READONLY",
            root="/tmp/pytest-1/x",
            trace="real-trace",
        ),
        _ev("2026-11-23T01:02:00+00:00", "HG-CONFIG-OK", "allow", trace="real-trace"),
    ]
    _write(repo / ".storage/harness/hook_events.jsonl", lines)
    r = collect_usage(repo, catalog=_CATALOG)
    assert r["excluded_test_events"]["by_signature"] == {"a": 0, "b": 1}
    assert r["excluded_test_events"]["by_rule"] == {"HG-STOP-OK": 1}
    assert r["rules"]["HG-BRONZE-READONLY"]["deny"] == 1


def test_derived_prefix_and_unmapped(tmp_path: Path) -> None:
    repo = tmp_path / "repo"
    lines = [
        _ev("2026-11-23T01:00:00+00:00", "HG-COMMIT-STALE-TREE"),
        _ev("2026-11-23T01:01:00+00:00", "HG-UNKNOWN-XYZ"),
        _ev("2026-11-23T01:02:00+00:00", "HG-PRE-OK", "allow"),
        _ev("2026-11-23T01:03:00+00:00", "HG-DONE-OK", "allow"),
    ]
    _write(repo / ".storage/harness/hook_events.jsonl", lines)
    r = collect_usage(repo, catalog=_CATALOG)
    assert r["rules"]["HG-COMMIT-STALE-TREE"]["feature"] == "stop_tree_state"
    assert r["features"]["stop_tree_state"]["deny"] == 1
    assert r["unmapped"] == {"HG-UNKNOWN-XYZ": 1}
    assert r["rules"]["HG-UNKNOWN-XYZ"]["feature"] == "unmapped"
    assert r["rules"]["HG-DONE-OK"]["feature"] == "informational"
    assert r["features"]["informational"]["allow"] == 2


def test_before_dedup_null_trace_and_missing(tmp_path: Path) -> None:
    repo = tmp_path / "repo"
    ev_a = _ev("2026-11-23T01:00:00+00:00", "HG-STOP-OK", "allow")
    lines = [
        ev_a,
        _ev("2026-11-26T01:00:00+00:00", "HG-STOP-OK", "allow"),
        _ev("2026-11-24T01:00:00+00:00", "HG-STOP-VERDICT-FAIL"),
        _ev("2026-11-24T02:00:00+00:00", "HG-STOP-VERDICT-FAIL"),
    ]
    _write(repo / ".storage/harness/hook_events.jsonl", lines)
    second = _write(tmp_path / "other.jsonl", [ev_a])
    missing = tmp_path / "gone.jsonl"
    r = collect_usage(
        repo,
        events=[second, missing],
        catalog=_CATALOG,
        before="2026-11-25T00:00:00Z",
    )
    t = r["totals"]
    assert t["duplicates"] == 1
    assert t["dropped_after_before"] == 1
    assert t["cleaned"] == 3
    _assert_conservation(t)
    assert r["rules"]["HG-STOP-VERDICT-FAIL"]["traces"] == 1
    assert str(missing) in r["missing"]


# SPEC-H37:AC-3 — the miner is read-only on every input and deterministic.
def test_read_only_and_determinism(tmp_path: Path) -> None:
    repo = tmp_path / "repo"
    src = _write(
        repo / ".storage/harness/hook_events.jsonl",
        [
            _ev("2026-11-23T01:00:00+00:00", "HG-STOP-STALE-TREE", preview={"a": 1}),
            _ev("2026-11-23T01:01:00+00:00", "HG-PRE-OK", "allow", preview={"b": 2}),
        ],
    )
    before_bytes = src.read_bytes()
    before_mtime = src.stat().st_mtime_ns
    argv = [
        "--repo",
        str(repo),
        "--catalog",
        str(_CATALOG),
        "--out",
        str(tmp_path / "out"),
        "--before",
        "2026-11-25T00:00:00Z",
    ]
    assert main(argv) == 0
    usage1 = (tmp_path / "out/usage.json").read_bytes()
    md1 = (tmp_path / "out/usage.md").read_bytes()
    assert b"--before" in md1
    assert main(argv) == 0
    assert (tmp_path / "out/usage.json").read_bytes() == usage1
    assert (tmp_path / "out/usage.md").read_bytes() == md1
    assert src.read_bytes() == before_bytes
    assert src.stat().st_mtime_ns == before_mtime


def test_conservation_property(tmp_path: Path) -> None:
    rng = random.Random(42)
    rules = ["HG-STOP-STALE-TREE", "HG-NO-VERIFY-BYPASS", "HG-PRE-OK", "HG-UNKNOWN-Q"]
    hosts = ["auto", "claude", "antigravity"]
    roots = [_ROOT, "/tmp/pytest-x/y", "/var/folders/z/0/T"]
    lines: list[str] = []
    for _ in range(200):
        ts = f"2026-11-{rng.randint(20, 30):02d}T{rng.randint(0, 23):02d}:00:00+00:00"
        roll = rng.random()
        if roll < 0.1:
            lines.append("not-json")
        elif roll < 0.15:
            lines.append(json.dumps({"timestamp_utc": ts, "decision": "deny"}))
        elif roll < 0.2:
            lines.append(json.dumps({"timestamp_utc": ts, "rule_id": 7, "decision": "deny"}))
        elif roll < 0.25 and lines:
            lines.append(rng.choice(lines))
        else:
            lines.append(
                _ev(
                    ts,
                    rng.choice(rules),
                    rng.choice(["allow", "deny", "warn"]),
                    host=rng.choice(hosts),
                    root=rng.choice(roots),
                    trace=rng.choice([None, "t1", "t2"]),
                )
            )
    repo = tmp_path / "repo"
    _write(repo / ".storage/harness/hook_events.jsonl", lines)
    t = collect_usage(repo, catalog=_CATALOG)["totals"]
    assert t["lines_read"] == 200
    _assert_conservation(t)


# SPEC-H37:AC-4 — the precision report ships with its cleaned, precision, never-fired
# and candidate tables plus the command that reproduces them.
def test_precision_report_is_reproducible_and_complete() -> None:
    report = _REPO / "docs/reports/2026-12-01-feature-usage-signal.md"
    text = report.read_text(encoding="utf-8")
    assert "SPEC-H37" in text
    for section in (
        "## 1. Cleaned usage",
        "## 3. Precision (top-5 deny rules)",
        "## 4. Never fired",
        "## 5. Candidate list",
    ):
        assert section in text, f"missing {section}"
    assert "hkit-feature-usage" in text
    assert "| TP | FP | unclear |" in text
    assert "precision" in text
