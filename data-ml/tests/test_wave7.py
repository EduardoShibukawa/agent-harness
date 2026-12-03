"""Wave 7.1 invariants: per-project Gold isolation and faithful redaction counts."""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import duckdb

from hkit_data.bronze_jail import _sandboxed
from hkit_data.medallion import BronzeConfig, compute_table_checksum, run_medallion

_SECRET = "sk-live-secret9876543210"
_BEARER = "Bearer tok_canary_abcdefgh123"
_EMAIL = "carol.canary@example.net"
_KV = "api_key=supersecret_xyz987"
_BLOB = "a" * 300
_CANARIES = (_SECRET, "tok_canary_abcdefgh123", _EMAIL, "supersecret_xyz987", _BLOB)


def _setup_canary_bronze(tmp_path: Path) -> BronzeConfig:
    """Build a compact real filesystem Bronze source carrying redactable canaries."""
    gov = tmp_path / "gov"
    gov.mkdir()
    (gov / "GOV-001.md").write_text(f"# Rule\nContact {_EMAIL}\n", encoding="utf-8")

    ledger = tmp_path / "ledger.jsonl"
    ledger.write_text(
        json.dumps(
            {
                "id": "R-1",
                "session": "s1",
                "module": "x.py",
                "root_cause_class": "token_leak",
                "fix_type": "arch_refactor",
                "enforced_by": "tests/test_x.py",
                "summary": f"Blocked {_SECRET}",
            }
        )
        + "\n{corrupt-json-line\n",
        encoding="utf-8",
    )

    claude_proj = tmp_path / "claude" / "proj-alti"
    claude_proj.mkdir(parents=True)
    (claude_proj / "s1.jsonl").write_text(
        json.dumps(
            {
                "type": "user",
                "timestamp": "2026-11-20T10:00:00Z",
                "message": {"role": "user", "content": "Please review the handling"},
            }
        )
        + "\n"
        + json.dumps(
            {
                "type": "user",
                "timestamp": "2026-11-20T10:01:00Z",
                "message": {
                    "role": "user",
                    "content": [
                        {
                            "type": "tool_result",
                            "is_error": True,
                            "content": f"blocked: {_BEARER} {_EMAIL} {_KV} {_BLOB}",
                        }
                    ],
                },
            }
        )
        + "\n",
        encoding="utf-8",
    )

    return BronzeConfig(
        feedback_ledger_path=ledger,
        governance_dir=gov,
        alti_repo_dir=tmp_path / "no-git",
        opencode_db_path=tmp_path / "missing.db",
        claude_projects_dir=tmp_path / "claude",
        claude_glob_pattern="*alti*",
        agy_brain_dir=tmp_path / "missing-agy",
        pi_sessions_dir=tmp_path / "missing-pi",
        hkit_storage_dir=None,
        output_dir=tmp_path / "medallion",
    )


def test_project_isolation_positive_and_negative(tmp_path: Path) -> None:
    named = _setup_canary_bronze(tmp_path)
    named_out = named.output_dir
    stats = run_medallion(
        BronzeConfig(**{**named.__dict__, "project_name": "agent-harness", "output_dir": named_out})
    )

    project_root = named_out / "projects" / "agent-harness"
    for rel in (
        "silver/records.parquet",
        "silver/quarantine.parquet",
        "gold/session_signals.parquet",
        "gold/module_health.parquet",
        "gold/routing_outcomes.parquet",
        "gold/co_change_pairs.parquet",
        "gold/laya_weights.json",
        "manifest.json",
    ):
        assert (project_root / rel).exists(), f"missing isolated artifact {rel}"
    assert not (named_out / "gold").exists(), "legacy gold/ must be absent in isolated mode"

    manifest = json.loads((project_root / "manifest.json").read_text(encoding="utf-8"))
    assert manifest["project_name"] == "agent-harness"
    assert manifest["output_dir"] == str(project_root)
    assert stats["project_name"] == "agent-harness"
    assert stats["output_dir"] == str(project_root)

    legacy_dir = tmp_path / "legacy-medallion"
    legacy = BronzeConfig(**{**named.__dict__, "output_dir": legacy_dir})
    run_medallion(legacy)
    assert (legacy_dir / "gold/session_signals.parquet").exists()
    assert (legacy_dir / "manifest.json").exists()
    assert not (legacy_dir / "projects").exists(), "legacy layout must not create projects/"


def test_cli_run_project_name_isolates(tmp_path: Path) -> None:
    out_dir = tmp_path / ".storage/medallion"
    repo_dir = tmp_path / "repo"
    repo_dir.mkdir()
    env = {k: v for k, v in os.environ.items() if k != "HKIT_BRONZE_JAIL"}
    env["HOME"] = str(tmp_path)
    proc = subprocess.run(
        [
            sys.executable,
            "-m",
            "hkit_data.medallion",
            "run",
            "--project-name",
            "agent-harness",
            "--repo-dir",
            str(repo_dir),
            "--out-dir",
            str(out_dir),
        ],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    if sys.platform == "darwin" and _sandboxed():
        # Inside a Seatbelt-wrapped agent the jail must refuse to nest (owner decision 1:
        # medallion never runs inside an agent tree); hkit verify fails if jail code changed.
        assert proc.returncode != 0, proc.stdout
        assert "HG-BRONZE-JAIL" in proc.stderr, proc.stderr
        assert "parent is already sandboxed" in proc.stderr, proc.stderr
        assert not (out_dir / "projects").exists(), "a refused run must write nothing"
        return
    assert proc.returncode == 0, proc.stderr
    root = out_dir / "projects" / "agent-harness"
    assert (root / "gold/session_signals.parquet").exists()
    assert (root / "manifest.json").exists()
    assert not (out_dir / "gold").exists()


def test_redaction_count_and_zero_canary_leak(tmp_path: Path) -> None:
    cfg = _setup_canary_bronze(tmp_path)
    stats = run_medallion(BronzeConfig(**{**cfg.__dict__, "project_name": "agent-harness"}))
    root = cfg.output_dir / "projects" / "agent-harness"
    assert stats["quarantine_rows"] >= 1, "corrupt ledger line should be quarantined"

    conn = duckdb.connect()
    try:
        silver = conn.execute(
            f"SELECT source_type, redaction_count FROM read_parquet('"
            f"{(root / 'silver/records.parquet').as_posix()}')"
        ).fetchall()
        dumps = {
            rel: json.dumps(
                conn.execute(f"SELECT * FROM read_parquet('{(root / rel).as_posix()}')").fetchall()
            )
            for rel in (
                "silver/records.parquet",
                "silver/quarantine.parquet",
                "gold/session_signals.parquet",
            )
        }
    finally:
        conn.close()

    assert any(stype == "claude_session" and ct > 0 for stype, ct in silver), (
        "canary-bearing claude record must report a positive redaction_count"
    )
    for rel, text in dumps.items():
        for canary in _CANARIES:
            assert canary not in text, f"canary {canary[:24]!r} leaked into {rel}"


def test_project_isolated_idempotency(tmp_path: Path) -> None:
    cfg = BronzeConfig(
        **{**_setup_canary_bronze(tmp_path).__dict__, "project_name": "agent-harness"}
    )
    root = cfg.output_dir / "projects" / "agent-harness"
    rels = (
        "silver/records.parquet",
        "silver/quarantine.parquet",
        "gold/session_signals.parquet",
        "gold/module_health.parquet",
        "gold/routing_outcomes.parquet",
        "gold/co_change_pairs.parquet",
    )

    run_medallion(cfg)
    first = tuple(compute_table_checksum(root / rel) for rel in rels)
    run_medallion(cfg)
    second = tuple(compute_table_checksum(root / rel) for rel in rels)

    assert first == second, "project-isolated rerun must be byte-stable"
    # co_change_pairs is legitimately empty (fixture has no git history).
    assert all(count > 0 for count, _ in first[:3]), "expected non-empty core tables"


def test_bot_pi_session_bypasses_project_filter(tmp_path: Path) -> None:
    """Bot-telemetry Pi sessions ingest under a non-matching project filter."""
    pi_dir = tmp_path / "pi"
    pi_dir.mkdir()

    def _write(name: str, sid: str, prompt: str) -> None:
        rows = [
            {
                "type": "session",
                "id": sid,
                "timestamp": "2026-11-22T10:00:00Z",
                "cwd": "/work/proj-alti",
            },
            {"type": "message", "message": {"role": "user", "content": prompt}},
            {
                "type": "message",
                "message": {
                    "role": "assistant",
                    "content": "failed",
                    "stopReason": "error",
                    "errorMessage": "boom",
                },
            },
        ]
        (pi_dir / f"{name}.jsonl").write_text(
            "\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8"
        )

    _write("bot", "bot-session", "Review /.orca/bots/oracle/SOUL.md please")
    _write("plain", "plain-session", "Just ordinary work on the widget")

    cfg = BronzeConfig(
        **{
            **_setup_canary_bronze(tmp_path).__dict__,
            "project_name": "agent-harness",
            "pi_sessions_dir": pi_dir,
            "project_filter": "zzz-no-match",
        }
    )
    run_medallion(cfg)
    root = cfg.output_dir / "projects" / "agent-harness"
    conn = duckdb.connect()
    try:
        ids = {
            r[0]
            for r in conn.execute(
                "SELECT record_id FROM read_parquet('"
                f"{(root / 'gold/session_signals.parquet').as_posix()}')"
            ).fetchall()
        }
    finally:
        conn.close()
    assert "pi:bot-session" in ids, "bot session must bypass the non-matching project filter"
    assert "pi:plain-session" not in ids, "unrelated session must be skipped by the filter"


def test_bot_steward_slug_detection_zero_leak_and_gold_read(tmp_path: Path) -> None:
    """Synthetic bot-steward Pi session: agent=botslug, no secret leak, Gold read-back."""
    pi_dir = tmp_path / "pi"
    pi_dir.mkdir()
    bot_cwd = "/Users/shibuka/.orca/bots/bot-steward"
    rows = [
        {
            "type": "session",
            "id": "steward-session",
            "timestamp": "2026-11-22T12:00:00Z",
            "cwd": bot_cwd,
        },
        {
            "type": "message",
            "message": {
                "role": "user",
                "content": f"Review {bot_cwd}/SOUL.md using key {_SECRET}",
            },
        },
        {
            "type": "message",
            "message": {
                "role": "assistant",
                "content": "failed",
                "stopReason": "error",
                "errorMessage": "boom",
            },
        },
    ]
    (pi_dir / "steward.jsonl").write_text(
        "\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8"
    )
    cfg = BronzeConfig(
        **{
            **_setup_canary_bronze(tmp_path).__dict__,
            "project_name": "agent-harness",
            "pi_sessions_dir": pi_dir,
            "project_filter": "zzz-no-match",
        }
    )
    run_medallion(cfg)
    root = cfg.output_dir / "projects" / "agent-harness"
    conn = duckdb.connect()
    try:
        agent = conn.execute(
            "SELECT agent FROM read_parquet('"
            f"{(root / 'gold/session_signals.parquet').as_posix()}') "
            "WHERE record_id='pi:steward-session'"
        ).fetchone()
        gold_sql = (
            f"SELECT * FROM read_parquet('{(root / 'gold/session_signals.parquet').as_posix()}')"
        )
        gold_text = json.dumps(conn.execute(gold_sql).fetchall())
    finally:
        conn.close()
    assert agent is not None and agent[0] == "bot:bot-steward", (
        "bot-steward session must be tagged with its slug as the agent"
    )
    for canary in _CANARIES:
        assert canary not in gold_text, f"canary {canary[:24]!r} leaked into bot Gold row"
