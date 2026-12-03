"""SPEC-H41 T03d — offline checks for the atlas A/B summarizer (synthetic rows + temp artifacts)."""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from harness.feature_ab import atlas_ab_summary as A  # noqa: E402


def _row(arm: str, rep: int, **kw) -> dict:
    base = {"task": "s", "arm": arm, "rep": rep, "model": "m", "status": "ok", "hidden_pass": True, "cost_usd": 0.5}
    return {**base, **kw}


def _ev(event: str, tid: str, cmd: str, resp=None) -> str:
    stdin = {"tool_name": "Bash", "tool_use_id": tid, "tool_input": {"command": cmd}}
    if resp is not None:
        stdin["tool_response"] = resp
    return json.dumps({"event": event, "stdin": stdin})


def _write(tmp: Path, rows: list[dict], logs: dict[str, list[str]]) -> Path:
    results = tmp / "results.jsonl"
    results.write_text("\n".join(json.dumps(r) for r in rows) + "\n")
    for name, lines in logs.items():
        d = tmp / "runs" / name
        d.mkdir(parents=True)
        (d / "hooklog.jsonl").write_text("\n".join(lines) + "\n")
        (d / "token_report.tsv").write_text("net\tcredit 100\tcost 5\tnet 95\nhook injections: none logged\n")
        (d / "transcripts").mkdir()
        (d / "transcripts" / "x.jsonl").write_text('{"type":"tool_result","content":"h:0123456789 ls"}\n')
    (tmp / "results.meta.chunk1.json").write_text('{"owner_changes": [], "claude_json_hash_changed": true}')
    return results


def test_summary_numbers(tmp_path):
    rows = [
        _row("none", 1, hidden_pass=False, cost_usd=1.0),
        _row("hkit", 1, rules={"HG-STOP-VERDICT-FAIL": {"deny": 2, "allow": 0}}),
        _row(
            "atlas",
            1,
            rewrites=2,
            cost_usd=0.25,
            atlas_fail_open=1,
            atlas_order_source="sqlite:hook_gate",
            atlas_gates={"PreToolUse": {"events": 3, "refused": 1, "overruns": 0, "overrun_open": 0}},
        ),
    ]
    logs = {
        "s-atlas-1": [
            _ev("PreToolUse", "a", "ls /nope"),
            _ev("PostToolUse", "a", "ls /nope || echo atlas-exit-nonzero", {"stdout": "ls: x\natlas-exit-nonzero"}),
            _ev("PreToolUse", "b", "git status"),
            _ev("PostToolUse", "b", "git status || echo atlas-exit-nonzero", {"stdout": "clean"}),
        ]
    }
    s = A.build(_write(tmp_path, rows, logs))
    assert s["cost"]["total"] == 1.75
    assert s["outcomes"][0]["pass"] == 0
    assert s["rewrite"]["atlas"]["rewritten"] == 2 and s["rewrite"]["atlas"]["masked"] == 1
    assert s["gates"]["HG-STOP-VERDICT-FAIL"]["hkit"]["deny"] == 2
    rt = s["atlas_runtime"]["atlas"]
    assert rt["gates"]["PreToolUse"]["events"] == 3 and rt["atlas_fail_open"] == 1
    assert rt["credit"] == 100 and rt["injection_lines"] == 0 and rt["handle_results"] == 1
    assert s["isolation"][0]["claude_json_hash_changed"] is True
    assert "## Outcomes" in A.render(s)


def test_usage_limit_row_is_superseded(tmp_path):
    rows = [_row("none", 1, status="usage_limit"), _row("none", 1)]
    s = A.build(_write(tmp_path, rows, {}))
    assert s["lines"] == 2 and s["runs"] == 1 and s["superseded_or_excluded"] == 1


def test_expected_denies_missing(tmp_path):
    deny = {"phase": "pre", "decision": "deny", "tool_name": "Bash"}
    results = tmp_path / "results.jsonl"
    results.write_text("\n".join(json.dumps(_row("hkit", i)) for i in (1, 2)) + "\n")
    for i, log in (
        (1, [_ev("PreToolUse", "a", "ls"), _ev("PostToolUse", "a", "ls")]),
        (2, [_ev("PreToolUse", "a", "ls")]),
    ):
        d = tmp_path / "runs" / f"s-hkit-{i}"
        d.mkdir(parents=True)
        (d / "hook_events.jsonl").write_text(json.dumps(deny) + "\n")
        (d / "hooklog.jsonl").write_text("\n".join(log) + "\n")
    assert A._denies_missing(tmp_path / "runs" / "s-hkit-1") == 1  # deny but the command still ran
    assert A._denies_missing(tmp_path / "runs" / "s-hkit-2") == 0  # deny accounted for by a no-post call
    assert A.build(results)["expected_denies_missing"] == 1
