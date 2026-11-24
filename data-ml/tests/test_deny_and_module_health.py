"""Regression tests for deny-classification and module-health keying.

Kept in a dedicated module because test_medallion.py already sits at its 750-line
budget ceiling; these cases target the specific false-positive / key-collision
bugs reported against the Medallion pipeline.
"""

from __future__ import annotations

import json
import sqlite3
import tempfile
from pathlib import Path

import duckdb

from hkit_data.connectors import _ingest_opencode_db
from hkit_data.medallion import QuarantineRecord, SilverRecord, deny_signal


def _session_db(path: Path, *, directory: str, text: str) -> None:
    conn = sqlite3.connect(path)
    try:
        conn.execute(
            "CREATE TABLE session_v2 (id TEXT, directory TEXT, title TEXT, agent TEXT, "
            "model TEXT, time_created INTEGER, idle_outcome TEXT, resume_attempts INTEGER)"
        )
        conn.execute(
            "INSERT INTO session_v2 VALUES (?,?,?,?,?,?,?,?)",
            ("s1", directory, "t", "claude", "m", 1700000000000, "completed", 0),
        )
        conn.execute(
            "CREATE TABLE session_message (session_id TEXT, type TEXT, seq INTEGER, data TEXT)"
        )
        conn.execute(
            "INSERT INTO session_message VALUES (?,?,?,?)",
            (
                "s1",
                "user",
                1,
                json.dumps({"text": text, "content": []}),
            ),
        )
        conn.commit()
    finally:
        conn.close()


def _ingest(path: Path) -> list[SilverRecord]:
    silver: list[SilverRecord] = []
    quarantine: list[QuarantineRecord] = []
    _ingest_opencode_db(path, silver, quarantine, project_filter=None, all_projects=True)
    return silver


def test_prose_forbidden_is_not_a_deny_signal() -> None:
    assert deny_signal("forbidden by the brief") is False
    assert deny_signal("This path is forbidden by policy in the spec") is False
    assert deny_signal("the model said the change was denied in prose") is False


def test_real_hook_and_tool_denials_are_still_detected() -> None:
    assert deny_signal("permission denied") is True
    assert deny_signal("PreToolUse hook error") is True
    assert deny_signal("tool forbidden by gate") is True
    assert deny_signal("exit code 2") is True
    assert deny_signal("atr-d01") is True


def test_text_deny_false_positive_not_counted_in_silver() -> None:
    """Assistant prose in a user message must not inflate deny_count."""
    db = Path(tempfile.mkdtemp()) / "opencode.db"
    _session_db(db, directory="/tmp/alti-harness-eval", text="forbidden by the brief")
    silver = _ingest(db)
    assert len(silver) == 1
    assert silver[0].deny_count == 0


def test_module_health_key_distinguishes_worktrees() -> None:
    """Two worktree directories must not collapse into one module_key."""
    con = duckdb.connect()
    try:
        keys = [
            con.execute(
                "SELECT regexp_extract(?, 'dir=([^[:space:]]+)', 1)",
                [f"dir={directory} outcome=x"],
            ).fetchone()[0]
            for directory in (
                "/repo/agent-harness/alti-harness-eval",
                "/repo/agent-harness/alti-harness-blind",
            )
        ]
    finally:
        con.close()
    assert keys[0] != keys[1]
    assert keys[0].endswith("alti-harness-eval")
    assert keys[1].endswith("alti-harness-blind")
