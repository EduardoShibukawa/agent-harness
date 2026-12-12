"""SPEC-H35 AC-3 — passive process telemetry from hook events + Bronze sessions."""

from __future__ import annotations

import json
import sqlite3
from pathlib import Path
from typing import Any

import pytest

from hkit_data.process_telemetry import (
    collect_process_telemetry,
    main,
    write_process_telemetry,
)

SECRETS = ("sk-live-canary9876543210", "Bearer tok_canary1234567890")


def _hook_line(
    sid: str,
    timestamp: str,
    *,
    phase: str = "post",
    tool: str | None = None,
    path: str | None = None,
    command: str | None = None,
    rule: str = "HG-POST-OK",
    decision: str = "allow",
    reason: str = "clean execution",
) -> str:
    preview: dict[str, Any] = {"event": f"{phase}_tool_use", "session_id": sid}
    if tool:
        preview["tool_name"] = tool
    if path:
        preview["path"] = path
    if command:
        preview["redacted_cmd"] = command
    return json.dumps(
        {
            "timestamp_utc": timestamp,
            "phase": phase,
            "tool_name": tool,
            "target_path": path,
            "decision": decision,
            "rule_id": rule,
            "reason": reason,
            "host": "auto",
            "payload_preview": json.dumps(preview),
        }
    )


def _write_hook_events(path: Path, lines: list[str]) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path


def _collect(tmp_path: Path, **overrides: Any) -> dict[str, Any]:
    """Collect with every source pinned inside tmp_path (never real Bronze)."""
    defaults = dict(
        repo=tmp_path,
        hook_events=tmp_path / "missing-events.jsonl",
        opencode_db=tmp_path / "missing.db",
        claude_dir=tmp_path / "missing-claude",
        pi_dir=tmp_path / "missing-pi",
        all_projects=True,
    )
    defaults.update(overrides)
    return collect_process_telemetry(**defaults)


def _by_sid(result: dict[str, Any]) -> dict[str, dict[str, Any]]:
    return {s["session_id"]: s for s in result["sessions"]}


# SPEC-H35:AC-3 — passive test_first/red_observed from hook_events only.
def test_hook_events_test_first_red_and_red_before_green(tmp_path: Path) -> None:
    events = _write_hook_events(
        tmp_path / ".storage/harness/hook_events.jsonl",
        [
            _hook_line(
                "hook-tf", "2026-11-20T10:00:00Z", phase="pre", tool="write", path="tests/test_a.py"
            ),
            _hook_line("hook-tf", "2026-11-20T10:00:00Z", tool="write", path="tests/test_a.py"),
            _hook_line(
                "hook-tf",
                "2026-11-20T10:01:00Z",
                tool="shell",
                command="pytest -q",
                rule="HG-POST-RECORDED",
                reason="recorded failure 1/3",
            ),
            _hook_line(
                "hook-tf", "2026-11-20T10:02:00Z", phase="pre", tool="edit", path="src/a.py"
            ),
            _hook_line(
                "hook-if", "2026-11-20T10:00:00Z", phase="pre", tool="write", path="src/b.py"
            ),
            _hook_line(
                "hook-if", "2026-11-20T10:01:00Z", phase="pre", tool="write", path="tests/test_b.py"
            ),
            _hook_line("hook-none", "2026-11-20T10:00:00Z", tool="shell", command="echo hi"),
        ],
    )
    result = _collect(tmp_path, hook_events=events)
    rows = _by_sid(result)

    assert rows["hook-tf"]["test_first"] is True
    assert rows["hook-tf"]["red_observed"] is True
    assert rows["hook-tf"]["red_before_green"] is True
    assert (rows["hook-tf"]["test_files_written"], rows["hook-tf"]["impl_files_written"]) == (1, 1)
    assert rows["hook-if"]["test_first"] is False
    assert rows["hook-if"]["red_observed"] is False
    assert rows["hook-if"]["red_before_green"] is False
    assert rows["hook-none"]["test_first"] is None
    assert rows["hook-none"]["pain_score"] == 0
    assert result["session_count"] == 3
    assert result["pain_score_zero_count"] == 2

    defaulted = collect_process_telemetry(
        tmp_path,
        opencode_db=tmp_path / "missing.db",
        claude_dir=tmp_path / "missing-claude",
        pi_dir=tmp_path / "missing-pi",
        all_projects=True,
    )
    assert _by_sid(defaulted) == rows


def _seed_opencode(db_path: Path) -> None:
    conn = sqlite3.connect(db_path)
    conn.executescript(
        "CREATE TABLE session_v2 (id TEXT, directory TEXT, title TEXT, agent TEXT, model TEXT, "
        "time_created INTEGER, idle_outcome TEXT, resume_attempts INTEGER);"
        "CREATE TABLE session_message (session_id TEXT, type TEXT, seq INTEGER, data TEXT)"
    )
    conn.executemany(
        "INSERT INTO session_v2 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        [
            ("oc-tf", "/repo/alti", "first t", "build", "m1", 1700000000000, "ok", 0),
            ("oc-if", "/repo/alti", "impl first", "build", "m2", 1700000001000, "ok", 0),
            ("oc-zero", "/repo/alti", "quiet", "build", "m3", 1700000002000, "ok", 0),
        ],
    )
    conn.executemany(
        "INSERT INTO session_message VALUES (?, ?, ?, ?)",
        [
            (
                "oc-tf",
                "assistant",
                1,
                json.dumps(
                    {
                        "content": [
                            {
                                "type": "tool",
                                "name": "write",
                                "state": {"input": {"filePath": "tests/test_oc.py"}},
                            }
                        ]
                    }
                ),
            ),
            (
                "oc-tf",
                "assistant",
                2,
                json.dumps(
                    {
                        "content": [
                            {
                                "type": "tool",
                                "name": "shell",
                                "state": {
                                    "status": "error",
                                    "error": "assert",
                                    "metadata": {"exit": 1},
                                },
                            }
                        ]
                    }
                ),
            ),
            (
                "oc-tf",
                "assistant",
                3,
                json.dumps(
                    {
                        "content": [
                            {
                                "type": "tool",
                                "name": "edit",
                                "state": {"input": {"path": "src/oc.py"}},
                            }
                        ]
                    }
                ),
            ),
            (
                "oc-if",
                "assistant",
                1,
                json.dumps(
                    {
                        "content": [
                            {
                                "type": "tool",
                                "name": "write",
                                "state": {"input": {"filePath": "src/x.py"}},
                            }
                        ]
                    }
                ),
            ),
            (
                "oc-if",
                "assistant",
                2,
                json.dumps(
                    {
                        "content": [
                            {
                                "type": "tool",
                                "name": "write",
                                "state": {"input": {"filePath": "tests/test_x.py"}},
                            }
                        ]
                    }
                ),
            ),
        ],
    )
    conn.commit()
    conn.close()


def test_opencode_sqlite_process_signals_and_pain_zero(tmp_path: Path) -> None:
    db = tmp_path / "opencode.db"
    _seed_opencode(db)
    before = db.read_bytes()

    rows = _by_sid(_collect(tmp_path, opencode_db=db))

    assert rows["oc-tf"]["source_type"] == "opencode_session"
    assert rows["oc-tf"]["test_first"] is True
    assert rows["oc-tf"]["red_observed"] is True
    assert rows["oc-tf"]["red_before_green"] is True
    assert rows["oc-if"]["test_first"] is False
    assert rows["oc-if"]["red_observed"] is False
    assert rows["oc-zero"]["pain_score"] == 0
    assert rows["oc-zero"]["test_first"] is None
    assert db.read_bytes() == before


def _write_claude(claude_dir: Path) -> None:
    project = claude_dir / "proj-alti"
    project.mkdir(parents=True)
    red = json.dumps(
        {
            "type": "user",
            "timestamp": "2026-11-20T10:02:00Z",
            "message": {
                "role": "user",
                "content": [{"type": "tool_result", "is_error": True, "content": "AssertionError"}],
            },
        }
    )
    (project / "claude-tf.jsonl").write_text(
        "\n".join(
            [
                json.dumps(
                    {
                        "type": "user",
                        "timestamp": "2026-11-20T10:00:00Z",
                        "message": {"role": "user", "content": "write test first"},
                    }
                ),
                json.dumps(
                    {
                        "type": "assistant",
                        "timestamp": "2026-11-20T10:01:00Z",
                        "message": {
                            "model": "claude-opus",
                            "content": [
                                {
                                    "type": "tool_use",
                                    "name": "Write",
                                    "input": {"file_path": "tests/test_c.py"},
                                }
                            ],
                        },
                    }
                ),
                red,
                json.dumps(
                    {
                        "type": "assistant",
                        "timestamp": "2026-11-20T10:03:00Z",
                        "message": {
                            "content": [
                                {
                                    "type": "tool_use",
                                    "name": "Edit",
                                    "input": {"file_path": "src/c.py"},
                                }
                            ]
                        },
                    }
                ),
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    (project / "claude-if.jsonl").write_text(
        "\n".join(
            [
                json.dumps(
                    {
                        "type": "assistant",
                        "timestamp": "2026-11-20T10:00:00Z",
                        "message": {
                            "content": [
                                {
                                    "type": "tool_use",
                                    "name": "Write",
                                    "input": {"file_path": "src/d.py"},
                                }
                            ]
                        },
                    }
                ),
                json.dumps(
                    {
                        "type": "assistant",
                        "timestamp": "2026-11-20T10:01:00Z",
                        "message": {
                            "content": [
                                {
                                    "type": "tool_use",
                                    "name": "Write",
                                    "input": {"file_path": "tests/test_d.py"},
                                }
                            ]
                        },
                    }
                ),
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    (project / "claude-zero.jsonl").write_text(
        json.dumps(
            {
                "type": "user",
                "timestamp": "2026-11-20T10:00:00Z",
                "message": {"role": "user", "content": "hello"},
            }
        )
        + "\n",
        encoding="utf-8",
    )


def test_claude_jsonl_process_signals(tmp_path: Path) -> None:
    claude = tmp_path / "claude"
    _write_claude(claude)
    rows = _by_sid(_collect(tmp_path, claude_dir=claude))

    assert rows["claude-tf"]["source_type"] == "claude_session"
    assert rows["claude-tf"]["model"] == "claude-opus"
    assert rows["claude-tf"]["test_first"] is True
    assert rows["claude-tf"]["red_observed"] is True
    assert rows["claude-tf"]["red_before_green"] is True
    assert rows["claude-if"]["test_first"] is False
    assert rows["claude-if"]["red_observed"] is False
    assert rows["claude-zero"]["pain_score"] == 0


def _write_pi(pi_dir: Path) -> None:
    def msg(timestamp: str, content: list[dict[str, Any]], **extra: Any) -> str:
        return json.dumps(
            {
                "type": "message",
                "timestamp": timestamp,
                "message": {"role": "assistant", "content": content, **extra},
            }
        )

    (pi_dir / "ses-pi-tf.jsonl").write_text(
        "\n".join(
            [
                json.dumps({"type": "session", "id": "ses-pi-tf", "cwd": "/repo"}),
                msg(
                    "2026-11-20T10:00:00Z",
                    [
                        {
                            "type": "toolCall",
                            "name": "edit",
                            "arguments": {"path": "tests/test_p.py"},
                        }
                    ],
                ),
                msg("2026-11-20T10:01:00Z", [], isError=True, errorMessage="AssertionError"),
                msg(
                    "2026-11-20T10:02:00Z",
                    [{"type": "toolCall", "name": "write", "arguments": {"path": "src/p.py"}}],
                ),
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    (pi_dir / "ses-pi-if.jsonl").write_text(
        "\n".join(
            [
                json.dumps({"type": "session", "id": "ses-pi-if", "cwd": "/repo"}),
                msg(
                    "2026-11-20T10:00:00Z",
                    [{"type": "toolCall", "name": "write", "arguments": {"path": "src/q.py"}}],
                ),
                msg(
                    "2026-11-20T10:01:00Z",
                    [
                        {
                            "type": "toolCall",
                            "name": "write",
                            "arguments": {"path": "tests/test_q.py"},
                        }
                    ],
                ),
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    (pi_dir / "ses-pi-zero.jsonl").write_text(
        json.dumps({"type": "session", "id": "ses-pi-zero", "cwd": "/repo"}) + "\n",
        encoding="utf-8",
    )


def test_pi_jsonl_process_signals(tmp_path: Path) -> None:
    pi_dir = tmp_path / "pi"
    pi_dir.mkdir()
    _write_pi(pi_dir)
    rows = _by_sid(_collect(tmp_path, pi_dir=pi_dir))

    assert rows["ses-pi-tf"]["source_type"] == "pi_session"
    assert rows["ses-pi-tf"]["test_first"] is True
    assert rows["ses-pi-tf"]["red_observed"] is True
    assert rows["ses-pi-tf"]["red_before_green"] is True
    assert rows["ses-pi-if"]["test_first"] is False
    assert rows["ses-pi-if"]["red_observed"] is False
    assert rows["ses-pi-zero"]["pain_score"] == 0


def _seed_canary_sources(tmp_path: Path) -> dict[str, Path]:
    events = _write_hook_events(
        tmp_path / "hook.jsonl",
        [
            _hook_line(
                "canary-hook",
                "2026-11-20T10:00:00Z",
                tool="shell",
                command=f"curl -H 'Authorization: {SECRETS[1]}' --key {SECRETS[0]}",
            ),
        ],
    )
    db = tmp_path / "opencode.db"
    _seed_opencode(db)
    claude = tmp_path / "claude"
    _write_claude(claude)
    (claude / "proj-alti/claude-zero.jsonl").write_text(
        json.dumps(
            {
                "type": "user",
                "timestamp": "2026-11-20T10:00:00Z",
                "message": {"role": "user", "content": f"use {SECRETS[0]} and {SECRETS[1]}"},
            }
        )
        + "\n",
        encoding="utf-8",
    )
    pi_dir = tmp_path / "pi"
    pi_dir.mkdir()
    _write_pi(pi_dir)
    (pi_dir / "ses-pi-zero.jsonl").write_text(
        json.dumps({"type": "session", "id": "ses-pi-zero"})
        + "\n"
        + json.dumps(
            {
                "type": "message",
                "timestamp": "2026-11-20T10:00:00Z",
                "message": {"role": "user", "content": f"{SECRETS[0]} {SECRETS[1]}"},
            }
        )
        + "\n",
        encoding="utf-8",
    )
    return {"hook": events, "db": db, "claude": claude, "pi": pi_dir}


def _files_under(path: Path) -> dict[str, bytes]:
    return {str(p.relative_to(path.parent)): p.read_bytes() for p in path.rglob("*") if p.is_file()}


def test_canaries_redacted_and_bronze_unchanged(tmp_path: Path) -> None:
    sources = _seed_canary_sources(tmp_path)
    bronze = tmp_path / "bronze-snapshot"
    bronze.mkdir()
    before = {
        name: _files_under(src) if src.is_dir() else {src.name: src.read_bytes()}
        for name, src in sources.items()
    }

    out = write_process_telemetry(
        tmp_path / "out/telemetry.json",
        hook_events=sources["hook"],
        opencode_db=sources["db"],
        claude_dir=sources["claude"],
        pi_dir=sources["pi"],
        all_projects=True,
    )
    text = out.read_text(encoding="utf-8")
    payload = json.loads(text)

    for canary in SECRETS:
        assert canary not in text
    assert "[REDACTED_" in text
    assert payload["schema_version"] == "process-telemetry/1"
    assert payload["session_count"] == len(payload["sessions"])
    assert payload["pain_score_zero_count"] >= 3
    for name, src in sources.items():
        current = _files_under(src) if src.is_dir() else {src.name: src.read_bytes()}
        assert current == before[name], f"{name} Bronze source was modified"


# SPEC-H35:AC-3 — pain_score == 0 sessions are preserved (no survivorship bias).
def test_pain_zero_sessions_survive_collect_and_write(tmp_path: Path) -> None:
    events = _write_hook_events(
        tmp_path / "hook.jsonl",
        [
            _hook_line("zero", "2026-11-20T10:00:00Z", tool="shell", command="echo ok"),
            _hook_line(
                "hot",
                "2026-11-20T10:00:00Z",
                tool="shell",
                command="pytest -q",
                rule="HG-POST-RECORDED",
                reason="recorded failure 1/3",
            ),
        ],
    )
    collected = _collect(tmp_path, hook_events=events)
    rows = _by_sid(collected)
    assert rows["zero"]["pain_score"] == 0
    assert rows["hot"]["pain_score"] > 0

    out = write_process_telemetry(
        tmp_path / "nested/report.json",
        hook_events=events,
        opencode_db=tmp_path / "missing.db",
        claude_dir=tmp_path / "missing-claude",
        pi_dir=tmp_path / "missing-pi",
    )
    written = _by_sid(json.loads(out.read_text(encoding="utf-8")))
    assert written["zero"]["pain_score"] == 0
    assert written["hot"]["pain_score"] > 0


def test_main_cli_writes_and_prints(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    events = _write_hook_events(
        tmp_path / "hook.jsonl",
        [_hook_line("cli", "2026-11-20T10:00:00Z", tool="shell", command="echo ok")],
    )
    out = tmp_path / "cli.json"
    argv = [
        "--repo",
        str(tmp_path),
        "--out",
        str(out),
        "--hook-events",
        str(events),
        "--opencode-db",
        str(tmp_path / "missing.db"),
        "--claude-dir",
        str(tmp_path / "missing-claude"),
        "--pi-dir",
        str(tmp_path / "missing-pi"),
    ]
    assert main(argv) == 0
    assert _by_sid(json.loads(out.read_text(encoding="utf-8")))["cli"]["pain_score"] == 0
    capsys.readouterr()

    assert main([a for a in argv if a not in (str(out), "--out")]) == 0
    assert json.loads(capsys.readouterr().out)["session_count"] == 1
