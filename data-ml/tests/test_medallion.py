"""High-risk invariant tests (canary, idempotency, conservation, citations)."""

from __future__ import annotations

import json
import re
import sqlite3
import subprocess
from dataclasses import replace
from pathlib import Path

import duckdb
import jsonschema
import pytest
from jsonschema import Draft202012Validator

from hkit_data.connectors import _clip_redacted, _ingest_opencode_db
from hkit_data.medallion import (
    BronzeConfig,
    _contains_unredacted_secret,
    build_laya_calibration,
    compute_table_checksum,
    run_medallion,
    validate_mining_candidate,
)
from hkit_data.verify_common import validate_payload

_BASE_CANARIES = (
    "sk-live-secret9876543210",
    "tok_canary_abcdefgh123",
    "alice.canary@example.com",
    "sess_canary_99887766",
    "supersecret_123456",
)
_LAYERS = (
    "silver/records.parquet",
    "silver/quarantine.parquet",
    "gold/session_signals.parquet",
)
_GOLD_PROJECTIONS = (
    "routing_hit_rates.json",
    "module_health_top.json",
    "co_change_top.json",
    "pi_telemetry.json",
)


def _assert_layers_clean(
    cfg: BronzeConfig, rels: tuple[str, ...], canaries: tuple[str, ...]
) -> None:
    """Fail if any canary survives redaction in any Parquet layer."""
    with duckdb.connect() as conn:
        dumps = {
            rel: json.dumps(
                conn.execute(
                    f"SELECT * FROM read_parquet('{(cfg.output_dir / rel).as_posix()}')"
                ).fetchall()
            )
            for rel in rels
        }
    for label, text in dumps.items():
        for canary in canaries:
            assert canary not in text, f"canary {canary!r} leaked into {label}"


def _setup_canary_bronze(tmp_path: Path) -> BronzeConfig:
    gov = tmp_path / "gov"
    gov.mkdir()
    secret_canary = "sk-live-secret9876543210"
    bearer_canary = "Bearer tok_canary_abcdefgh123"
    email_canary = "alice.canary@example.com"
    cookie_canary = "cookie: sess_canary_99887766"
    token_kv = "api_key=supersecret_123456"

    (gov / "GOV-001-test.md").write_text(
        f"# Governance\nAlways fail closed.\nContact {email_canary}\n",
        encoding="utf-8",
    )
    ledger = tmp_path / "feedback_ledger.jsonl"
    ledger.write_text(
        json.dumps(
            {
                "id": "ARCH-01",
                "session": "s1",
                "module": "auth.py",
                "root_cause_class": "token_leak",
                "fix_type": "arch_refactor",
                "enforced_by": "tests/test_auth.py",
                "summary": (
                    f"Blocked {secret_canary}, {bearer_canary}, {cookie_canary}, and {token_kv}"
                ),
            }
        )
        + "\n{corrupt_json_line\n",
        encoding="utf-8",
    )

    claude_proj = tmp_path / "claude" / "proj-alti-test"
    claude_proj.mkdir(parents=True)
    (claude_proj / "valid.jsonl").write_text(
        json.dumps(
            {
                "type": "user",
                "timestamp": "2026-11-20T10:00:00Z",
                "message": {"role": "user", "content": f"Check {secret_canary} handling"},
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
                            "content": f"PreToolUse blocked: {bearer_canary} {email_canary}",
                        }
                    ],
                },
            }
        )
        + "\n",
        encoding="utf-8",
    )
    (claude_proj / "corrupt.jsonl").write_text(
        f"{{not-valid-json {cookie_canary} {token_kv}\n", encoding="utf-8"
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
        schemas_dir=Path("/Users/shibuka/orca/agent-harness/schemas"),
    )


def test_secret_pii_canary_zero_leak(tmp_path: Path) -> None:
    cfg = _setup_canary_bronze(tmp_path)
    run_medallion(cfg)

    _assert_layers_clean(cfg, _LAYERS, _BASE_CANARIES)


def test_medallion_idempotency_2x(tmp_path: Path) -> None:
    cfg = _setup_canary_bronze(tmp_path)
    run_medallion(cfg)
    s1 = compute_table_checksum(cfg.output_dir / "silver/records.parquet")
    g1 = compute_table_checksum(cfg.output_dir / "gold/session_signals.parquet")
    m1 = compute_table_checksum(cfg.output_dir / "gold/module_health.parquet")

    run_medallion(cfg)
    s2 = compute_table_checksum(cfg.output_dir / "silver/records.parquet")
    g2 = compute_table_checksum(cfg.output_dir / "gold/session_signals.parquet")
    m2 = compute_table_checksum(cfg.output_dir / "gold/module_health.parquet")

    assert s1 == s2 and s1[0] > 0
    assert g1 == g2 and g1[0] > 0
    assert m1 == m2 and m1[0] > 0


def test_routing_outcomes_and_co_change_pairs_invariants(tmp_path: Path) -> None:
    cfg = _setup_canary_bronze(tmp_path)

    # Tiny local git repo (NOT the protected Bronze corpus) with one fix commit
    # touching two files.
    repo = tmp_path / "tiny-repo"
    repo.mkdir()
    subprocess.run(["git", "init", "-q", str(repo)], check=True)
    (repo / "a.py").write_text("x = 1\n", encoding="utf-8")
    (repo / "b.py").write_text("y = 2\n", encoding="utf-8")
    subprocess.run(["git", "-C", str(repo), "add", "a.py", "b.py"], check=True)
    subprocess.run(
        [
            "git",
            "-C",
            str(repo),
            "-c",
            "user.email=canary@example.com",
            "-c",
            "user.name=Canary",
            "commit",
            "-q",
            "-m",
            "fix: bug",
        ],
        check=True,
    )
    cfg = replace(cfg, alti_repo_dir=repo)

    routing_path = cfg.output_dir / "gold/routing_outcomes.parquet"
    copairs_path = cfg.output_dir / "gold/co_change_pairs.parquet"

    stats = run_medallion(cfg)
    assert "routing_outcomes" in stats and "co_change_pairs" in stats
    assert routing_path.exists() and copairs_path.exists()

    conn = duckdb.connect()
    try:
        bps = [
            row[0]
            for row in conn.execute(
                f"SELECT hit_rate_bps FROM read_parquet('{routing_path.as_posix()}')"
            ).fetchall()
        ]
        co_rows = conn.execute(
            f"SELECT file_a, file_b, co_change_count FROM read_parquet('{copairs_path.as_posix()}')"
        ).fetchall()
    finally:
        conn.close()

    assert bps, "expected at least one routing outcome from canary sessions"
    assert all(0 <= value <= 10000 for value in bps)
    assert co_rows == [("a.py", "b.py", 1)]

    r1 = compute_table_checksum(routing_path)
    c1 = compute_table_checksum(copairs_path)
    run_medallion(cfg)
    assert compute_table_checksum(routing_path) == r1 and r1[0] > 0
    assert compute_table_checksum(copairs_path) == c1 and c1[0] > 0


def test_medallion_conservation(tmp_path: Path) -> None:
    cfg = _setup_canary_bronze(tmp_path)
    stats = run_medallion(cfg)

    assert stats["bronze_ingested"] == 5
    assert stats["silver_rows"] == 3
    assert stats["quarantine_rows"] == 2
    assert stats["conservation_ok"] is True
    assert stats["bronze_ingested"] == stats["silver_rows"] + stats["quarantine_rows"]

    # The on-disk ETL manifest mirrors the conservation invariants with valid
    # checksum counts and a UTC timestamp in YYYY-MM-DDTHH:MM:SSZ form.
    manifest = json.loads((cfg.output_dir / "manifest.json").read_text("utf-8"))
    assert manifest["conservation_ok"] is True
    assert manifest["bronze_ingested"] == manifest["silver_rows"] + manifest["quarantine_rows"]
    assert manifest["silver_checksum"]["count"] == stats["silver_rows"]
    assert manifest["gold_checksum"]["count"] == stats["gold_rows"]
    assert manifest["silver_checksum"]["sum_hash"]
    assert manifest["gold_checksum"]["sum_hash"]
    assert re.fullmatch(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z", manifest["timestamp_utc"])


def test_citation_validator_negative_and_positive(tmp_path: Path) -> None:
    cfg = _setup_canary_bronze(tmp_path)
    run_medallion(cfg)
    silver_p = cfg.output_dir / "silver/records.parquet"
    schema_p = cfg.schemas_dir / "mining_candidate.schema.json"

    base_candidate = {
        "candidate_id": "CAND-001",
        "pain_category": "hook_bypass",
        "scope_classification": "user_harness",
        "title": "Agents blocked on governance hooks",
        "summary": "PreToolUse hook blocked bypass attempts during execution.",
        "severity": "P0",
        "frequency_count": 3,
        "proposed_mitigation": "Expose deterministic verify CLI with explicit remediation hints.",
    }

    valid = {
        **base_candidate,
        "citations": [
            {
                "ref": "gov:GOV-001-test.md",
                "source_type": "governance_doc",
                "verbatim_quote": "Always fail closed.",
            }
        ],
    }
    ok, errs = validate_mining_candidate(valid, silver_p, schema_p)
    assert ok is True, errs

    fake_ref = {
        **base_candidate,
        "citations": [
            {
                "ref": "gov:NON_EXISTENT.md",
                "source_type": "governance_doc",
                "verbatim_quote": "Always fail closed.",
            }
        ],
    }
    ok_ref, errs_ref = validate_mining_candidate(fake_ref, silver_p, schema_p)
    assert ok_ref is False and any("unknown ref" in e for e in errs_ref)

    fake_quote = {
        **base_candidate,
        "citations": [
            {
                "ref": "gov:GOV-001-test.md",
                "source_type": "governance_doc",
                "verbatim_quote": "Invented quote never present in source",
            }
        ],
    }
    ok_q, errs_q = validate_mining_candidate(fake_quote, silver_p, schema_p)
    assert ok_q is False and any("verbatim_quote not found" in e for e in errs_q)


def test_evidence_receipt_contract_and_live_hkit_hooks() -> None:
    repo_root = Path(__file__).resolve().parents[2]
    schema = json.loads((repo_root / "schemas/evidence_receipt.schema.json").read_text("utf-8"))
    validator = jsonschema.Draft202012Validator(schema)

    receipt_path = repo_root / ".storage/receipts/latest.json"
    if receipt_path.exists():
        receipt = json.loads(receipt_path.read_text("utf-8"))
        validator.validate(receipt)
        bad_extra = {**receipt, "unexpected_field": True}
        with pytest.raises(jsonschema.ValidationError):
            validator.validate(bad_extra)
        bad_hash = {**receipt, "working_tree_hash": "sha256:1234"}
        with pytest.raises(jsonschema.ValidationError):
            validator.validate(bad_hash)

    hkit_bin = repo_root / "target/release/hkit"
    if hkit_bin.exists():
        allow = subprocess.run(
            [str(hkit_bin), "hook", "pre", "--tool", "Bash", "--cmd", "git log -n 3"],
            capture_output=True,
            text=True,
            check=False,
        )
        assert allow.returncode == 0
        deny = subprocess.run(
            [str(hkit_bin), "hook", "pre", "--tool", "Bash", "--cmd", "git commit -n -m x"],
            capture_output=True,
            text=True,
            check=False,
        )
        assert deny.returncode == 2


def test_laya_weights_and_medallion_line_budget(tmp_path: Path) -> None:
    repo_root = Path(__file__).resolve().parents[2]
    # Both deep modules and the test module must stay within the post-format budget.
    for rel in (
        "data-ml/src/hkit_data/connectors.py",
        "data-ml/src/hkit_data/medallion.py",
        "data-ml/src/hkit_data/reporting.py",
        "data-ml/tests/test_medallion.py",
    ):
        source = (repo_root / rel).read_text("utf-8")
        assert 150 <= len(source.splitlines()) <= 750, f"{rel} line budget violated"

    # Calibration with >=200 routing outcomes yields a deterministic escalate-only
    # payload with positive integer bps weights in both gold JSON files.
    gold_dir = tmp_path / "gold"
    gold_dir.mkdir(parents=True)
    rows = []
    for idx in range(220):
        rows.append(
            {
                "http_404_count": idx % 5,
                "model_slug": f"m{idx % 7}",
                "avg_thrash_count": float(idx % 3),
                "success_sessions": 8,
                "failed_sessions": 2,
                "avg_pain_score": float(idx % 4),
                "total_sessions": 10,
                "hit_rate_bps": 8000,
                "recommended_pool": "frontier_reasoner",
            }
        )
    with duckdb.connect() as conn:
        conn.execute(
            "CREATE TABLE routing AS SELECT * FROM (SELECT "
            "0::BIGINT AS http_404_count, '' AS model_slug, 0.0::DOUBLE AS avg_thrash_count, "
            "0::BIGINT AS success_sessions, 0::BIGINT AS failed_sessions, "
            "0.0::DOUBLE AS avg_pain_score, 0::BIGINT AS total_sessions, "
            "0::INTEGER AS hit_rate_bps, '' AS recommended_pool) WHERE FALSE"
        )
        for r in rows:
            conn.execute(
                "INSERT INTO routing VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                tuple(r.values()),
            )
        conn.execute(f"COPY routing TO '{gold_dir / 'routing_outcomes.parquet'}' (FORMAT PARQUET)")
    payload = build_laya_calibration(tmp_path)
    assert payload["mode"] == "escalate_only"
    assert payload["sample_size"] >= 200
    weights = []
    for key in ("error", "thrash", "deny", "rework"):
        assert isinstance(payload[key + "_weight"], int) and payload[key + "_weight"] > 0
        assert payload[key + "_weight"] == payload[key + "_weight_bps"]
        weights.append(payload[key + "_weight"])
    # Two isolated errors (or any doubled max signal) must escalate, but a
    # single error must not: the threshold is twice the largest isolated weight.
    assert payload["escalate_threshold_bps"] == 2 * max(weights)
    assert payload["escalate_threshold_bps"] >= 2 * payload["error_weight_bps"]
    assert payload["error_weight_bps"] == max(weights)
    for name in ("laya_weights.json", "laya_calibration.json"):
        written = json.loads((gold_dir / name).read_text("utf-8"))
        assert written == payload

    # run_medallion auto-generates the weights on a fresh BronzeConfig output dir.
    cfg = _setup_canary_bronze(tmp_path)
    run_medallion(cfg)
    auto = json.loads((cfg.output_dir / "gold/laya_weights.json").read_text("utf-8"))
    assert auto["mode"] == "escalate_only"
    auto_weights = []
    for key in ("error", "thrash", "deny", "rework"):
        assert auto[key + "_weight_bps"] > 0
        auto_weights.append(auto[key + "_weight_bps"])
    assert auto["escalate_threshold_bps"] == 2 * max(auto_weights)
    assert auto["escalate_threshold_bps"] >= 2 * auto["error_weight_bps"]
    assert auto["error_weight_bps"] == max(auto_weights)

    # All three declarative language packs exist, parse, and are within 25 lines
    # with the required keys.
    for lang in ("rust", "python", "typescript"):
        pack_path = repo_root / "packs" / f"{lang}.json"
        assert pack_path.exists()
        pack_lines = pack_path.read_text("utf-8").splitlines()
        assert len(pack_lines) <= 25
        pack = json.loads("\n".join(pack_lines))
        for key in (
            "language",
            "extensions",
            "verify_commands",
            "symbol_prefixes",
            "suppression_markers",
        ):
            assert key in pack


def test_agy_pi_hkit_connectors_canary_quarantine_conservation_and_idempotency(
    tmp_path: Path,
) -> None:
    base = _setup_canary_bronze(tmp_path)

    secret_canary = "ghp_abcdefghijklmnopqrstuvwxyz0123456789"
    bearer_canary = "Bearer tok2_canary_abcdefgh"
    email_canary = "bob.canary@example.org"
    kv_canary = "api_key=supersecret_xyz987"
    blob_canary = "a" * 300

    # AGY: one flat transcript + one nested .system_generated/logs transcript,
    # plus one corrupt transcript that must be quarantined.
    agy = tmp_path / "agy-brain"
    flat = agy / "conv-flat"
    flat.mkdir(parents=True)
    (flat / "transcript.jsonl").write_text(
        "\n".join(
            [
                json.dumps(
                    {
                        "created_at": "2026-11-19T10:00:00Z",
                        "model": "gemini-3-pro",
                        "type": "USER_INPUT",
                        "content": f"check {secret_canary} {blob_canary}",
                    }
                ),
                json.dumps(
                    {
                        "type": "ASSERTION",
                        "status": "ERROR",
                        "content": f"blocked: {bearer_canary} {email_canary} {kv_canary}",
                    }
                ),
                json.dumps(
                    {
                        "type": "TOOL_CALL",
                        "tool_calls": [
                            {"name": "edit_file"},
                            {"name": "write_file"},
                            {"name": "edit_file"},
                        ],
                    }
                ),
            ]
        ),
        encoding="utf-8",
    )
    nested = agy / "conv-nested" / ".system_generated" / "logs"
    nested.mkdir(parents=True)
    (nested / "transcript.jsonl").write_text(
        json.dumps(
            {"created_at": "2026-11-19T11:00:00Z", "type": "USER_INPUT", "content": "alti nested"}
        ),
        encoding="utf-8",
    )
    corrupt = agy / "conv-corrupt"
    corrupt.mkdir()
    (corrupt / "transcript.jsonl").write_text("{not-valid-json\n", encoding="utf-8")

    # Pi: one valid session with repeated edit/write on the same file (rework)
    # + one corrupt jsonl that must be quarantined.
    pi = tmp_path / "pi-sessions"
    pi_valid = pi / "proj-alti"
    pi_valid.mkdir(parents=True)
    pi_rows = [
        {"type": "session", "id": "pi-sess-1", "timestamp": "2026-11-19T12:00:00Z", "cwd": "/repo"},
        {
            "type": "message",
            "timestamp": "2026-11-19T12:01:00Z",
            "message": {
                "role": "user",
                "content": [{"type": "text", "text": f"hi {secret_canary} {email_canary}"}],
                "model": "qwen3",
                "provider": "ollama",
            },
        },
    ]
    for _ in range(3):
        pi_rows.append(
            {
                "type": "message",
                "timestamp": "2026-11-19T12:02:00Z",
                "message": {
                    "role": "assistant",
                    "content": [
                        {"type": "toolCall", "name": "edit", "arguments": {"path": "/repo/a.py"}}
                    ],
                    "isError": True,
                    "errorMessage": f"denied {bearer_canary} {kv_canary}",
                },
            }
        )
    (pi_valid / "session.jsonl").write_text(
        "\n".join(json.dumps(r) for r in pi_rows), encoding="utf-8"
    )
    pi_corrupt = pi / "proj-alti-bad"
    pi_corrupt.mkdir()
    (pi_corrupt / "bad.jsonl").write_text("{broken\n", encoding="utf-8")

    # hkit telemetry: valid receipt + hook_state, plus one corrupt receipt.
    hkit_store = tmp_path / "hkit-storage"
    receipts = hkit_store / "receipts"
    receipts.mkdir(parents=True)
    (receipts / "r1.json").write_text(
        json.dumps(
            {
                "receipt_id": "RCP-1",
                "verdict": "FAIL",
                "tests_failed": 2,
                "ratchet_status": "FAIL",
                "command": f"verify --token {secret_canary}",
                "summary": f"blocked: {bearer_canary} {email_canary} {blob_canary}",
                "timestamp_utc": "2026-11-19T13:00:00Z",
            }
        ),
        encoding="utf-8",
    )
    (receipts / "r2.json").write_text("{not-json\n", encoding="utf-8")
    (hkit_store / "hook_state.json").write_text(
        json.dumps(
            {
                "last_failure_signature": f"{kv_canary} {secret_canary}",
                "consecutive_failures": 3,
                "thrash_count": 2,
                "total_denies": 4,
                "rework_count": 5,
            }
        ),
        encoding="utf-8",
    )

    cfg = replace(
        base,
        agy_brain_dir=agy,
        pi_sessions_dir=pi,
        hkit_storage_dir=hkit_store,
        all_projects=True,
    )
    stats = run_medallion(cfg)

    assert stats["conservation_ok"] is True
    assert stats["bronze_ingested"] == stats["silver_rows"] + stats["quarantine_rows"]
    # base=5 ingested (3 silver + 2 quarantine); AGY 3 (2 silver+1 quarantine),
    # Pi 2 (1 silver+1 quarantine), hkit 3 (2 silver+1 quarantine).
    assert stats["bronze_ingested"] == 13
    assert stats["quarantine_rows"] == 5

    conn = duckdb.connect()
    try:
        silver_p = (cfg.output_dir / "silver/records.parquet").as_posix()
        gold_p = (cfg.output_dir / "gold/session_signals.parquet").as_posix()
        silver_rows = conn.execute(
            "SELECT source_type, session_id, error_count, deny_count, rework_count, "
            f"content_redacted FROM read_parquet('{silver_p}')"
        ).fetchall()
        gold_rows = conn.execute(f"SELECT source_type FROM read_parquet('{gold_p}')").fetchall()
    finally:
        conn.close()

    types = [r[0] for r in silver_rows]
    for expected in ("agy_session", "pi_session", "hkit_receipt", "hkit_hook_state"):
        assert expected in types, f"{expected} not present in silver"

    # Pi repeated edit/write to one file produces a positive rework count.
    pi_silver = [r for r in silver_rows if r[0] == "pi_session"]
    assert pi_silver and pi_silver[0][4] >= 1
    # AGY 3 tool_calls with 2 offset yields a positive rework count.
    agy_silver = [r for r in silver_rows if r[0] == "agy_session"]
    assert agy_silver and any(r[4] >= 1 for r in agy_silver)

    # New source types are included in Gold routing/session signals.
    gold_types = {g[0] for g in gold_rows}
    assert "agy_session" in gold_types and "pi_session" in gold_types
    assert "hkit_receipt" in gold_types and "hkit_hook_state" in gold_types

    # Zero secret/PII leakage across all Parquet layers, including 300-char blob.
    canaries = (*_BASE_CANARIES, secret_canary, bearer_canary, email_canary, kv_canary, blob_canary)
    _assert_layers_clean(cfg, _LAYERS, canaries)
    pi_projection = json.loads((cfg.output_dir / "gold/pi_telemetry.json").read_text("utf-8"))
    assert pi_projection["rows"] and all(c not in json.dumps(pi_projection) for c in canaries)

    # Connector excerpt clipping is capped at 256 chars, including for a
    # 300-char unredacted blob delivered through the hkit receipt summary.
    assert len(_clip_redacted(blob_canary)) <= 256

    # Idempotency: a second run yields byte-identical checksums for all layers.
    s1 = compute_table_checksum(cfg.output_dir / "silver/records.parquet")
    g1 = compute_table_checksum(cfg.output_dir / "gold/session_signals.parquet")
    run_medallion(cfg)
    assert compute_table_checksum(cfg.output_dir / "silver/records.parquet") == s1
    assert compute_table_checksum(cfg.output_dir / "gold/session_signals.parquet") == g1


def test_harness_config_schema_contract() -> None:
    repo_root = Path(__file__).resolve().parents[2]
    schema = json.loads((repo_root / "schemas/harness_config.schema.json").read_text("utf-8"))
    validator = Draft202012Validator(schema)

    valid = {
        "version": 1,
        "project_name": "agent-harness",
        "stacks": ["rust", "python", "typescript"],
        "verify_commands": {"python": ["uv run pytest -q"]},
        "quota_threshold_pct": 80,
    }
    validator.validate(valid)

    with pytest.raises(jsonschema.ValidationError):
        validator.validate({**valid, "unexpected_field": True})
    with pytest.raises(jsonschema.ValidationError):
        validator.validate({**valid, "version": 2})
    with pytest.raises(jsonschema.ValidationError):
        validator.validate({**valid, "quota_threshold_pct": 101})
    with pytest.raises(jsonschema.ValidationError):
        validator.validate({"version": 1})  # missing required project_name


def _seed_opencode_db(db_path: Path, secret: str) -> None:
    conn = sqlite3.connect(db_path)
    conn.executescript(
        "CREATE TABLE session_v2 (id TEXT, directory TEXT, title TEXT, agent TEXT, model TEXT, "
        "time_created INTEGER, idle_outcome TEXT, resume_attempts INTEGER);"
        "CREATE TABLE session_message (session_id TEXT, type TEXT, seq INTEGER, data TEXT)"
    )
    conn.executemany(
        "INSERT INTO session_v2 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        [
            ("ses-alti", "/repo/alti", "alti", "build", "m1", 1700000000000, "ok", 0),
            ("ses-harness", "/repo/agent-harness", "h", "build", "m2", 1700000001000, "o", 0),
        ],
    )
    conn.executemany(
        "INSERT INTO session_message VALUES (?, ?, ?, ?)",
        [
            ("ses-alti", "user", 1, json.dumps({"text": f"alti {secret}"})),
            ("ses-alti", "assistant", 2, f"{{bad json {secret}"),
            ("ses-harness", "user", 1, json.dumps({"text": f"harness {secret}"})),
        ],
    )
    conn.commit()
    conn.close()


def test_opencode_db_project_filter_all_projects_redaction_quarantine(tmp_path: Path) -> None:
    secret, db_path = "sk-live-opencode9876543210", tmp_path / "opencode.db"
    _seed_opencode_db(db_path, secret)
    silver: list = []
    quarantine: list = []
    assert _ingest_opencode_db(db_path, silver, quarantine, project_filter="agent-harness") == 1
    assert [r.session_id for r in silver] == ["ses-harness"] and not quarantine
    assert secret not in silver[0].content_redacted
    silver, quarantine = [], []
    assert _ingest_opencode_db(db_path, silver, quarantine, all_projects=True) == 2
    assert [r.session_id for r in silver] == ["ses-harness"]
    assert [q.raw_id for q in quarantine] == ["opencode:ses-alti"]
    assert secret not in quarantine[0].raw_excerpt_redacted


def test_hkit_history_jsonl_conservation_redaction_idempotency(tmp_path: Path) -> None:
    secret = "sk-live-history9876543210"
    token, email = "ghp_abcdefghijklmnopqrstuvwxyz0123456789", "history.canary@example.com"
    store = tmp_path / "hkit-store"
    receipts = store / "receipts"
    receipts.mkdir(parents=True)
    rows = [
        {"receipt_id": "RCP-H1", "verdict": "PASS", "summary": f"verify --token {secret}"},
        {"receipt_id": "RCP-H2", "verdict": "FAIL", "summary": f"blocked {token} {email}"},
    ]
    body = "\n".join([json.dumps(r) for r in rows] + [f"{{not-json {email} {secret}"]) + "\n\n"
    (receipts / "history.jsonl").write_text(body, encoding="utf-8")
    cfg = replace(
        _setup_canary_bronze(tmp_path),
        hkit_storage_dir=store,
        output_dir=tmp_path / "history-medallion",
    )
    stats = run_medallion(cfg)
    assert stats["bronze_ingested"] == 8
    assert stats["silver_rows"] == 5 and stats["quarantine_rows"] == 3
    assert stats["conservation_ok"] is True

    with duckdb.connect() as conn:
        ids = sorted(
            r[0]
            for r in conn.execute(
                "SELECT record_id FROM read_parquet('"
                f"{(cfg.output_dir / 'silver/records.parquet').as_posix()}"
                "') WHERE source_type = 'hkit_receipt'"
            ).fetchall()
        )
    assert ids == ["hkit:history:1:RCP-H1", "hkit:history:2:RCP-H2"]
    _assert_layers_clean(cfg, _LAYERS, (secret, token, email))

    silver_rel = _LAYERS[0]
    s1 = compute_table_checksum(cfg.output_dir / silver_rel)
    g1 = compute_table_checksum(cfg.output_dir / "gold/session_signals.parquet")
    run_medallion(cfg)
    assert compute_table_checksum(cfg.output_dir / silver_rel) == s1
    assert compute_table_checksum(cfg.output_dir / "gold/session_signals.parquet") == g1


@pytest.mark.parametrize("name", _GOLD_PROJECTIONS)
def test_gold_json_projection_contract(tmp_path: Path, name: str, monkeypatch) -> None:
    monkeypatch.setattr("hkit_data.medallion._GOLD_JSON_LIMIT", 1)
    cfg = _setup_canary_bronze(tmp_path)
    run_medallion(cfg)
    payload = json.loads((cfg.output_dir / "gold" / name).read_text("utf-8"))
    validate_payload("gold_projections.schema.json", payload)
    assert len(payload["rows"]) <= 1
    assert all(c not in json.dumps(payload) for c in _BASE_CANARIES)
    assert all(not _contains_unredacted_secret(json.dumps(r)) for r in payload["rows"])
    with pytest.raises(jsonschema.ValidationError):
        validate_payload("gold_projections.schema.json", {**payload, "extra": True})
