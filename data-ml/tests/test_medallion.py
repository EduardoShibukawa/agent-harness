"""High-risk invariant tests (canary, idempotency, conservation, citations)."""

from __future__ import annotations

import json
import re
import subprocess
from dataclasses import replace
from pathlib import Path

import duckdb
import jsonschema
import pytest

from hkit_data.medallion import (
    BronzeConfig,
    build_laya_calibration,
    compute_table_checksum,
    run_medallion,
    validate_mining_candidate,
)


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
        output_dir=tmp_path / "medallion",
        schemas_dir=Path("/Users/shibuka/orca/agent-harness/schemas"),
    )


def test_secret_pii_canary_zero_leak(tmp_path: Path) -> None:
    cfg = _setup_canary_bronze(tmp_path)
    run_medallion(cfg)

    canaries = [
        "sk-live-secret9876543210",
        "tok_canary_abcdefgh123",
        "alice.canary@example.com",
        "sess_canary_99887766",
        "supersecret_123456",
    ]
    conn = duckdb.connect()
    try:
        for rel in (
            "silver/records.parquet",
            "silver/quarantine.parquet",
            "gold/session_signals.parquet",
        ):
            text_dump = json.dumps(
                conn.execute(
                    f"SELECT * FROM read_parquet('{(cfg.output_dir / rel).as_posix()}')"
                ).fetchall()
            )
            for canary in canaries:
                assert canary not in text_dump, f"Secret canary {canary} leaked into {rel}"
    finally:
        conn.close()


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
