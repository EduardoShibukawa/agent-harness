"""Mining-candidate validation, Gold analytics, scorecards, and Laya calibration.

This module owns the Gold reporting surface: citation validation, batch shard
export, the learnings catalog, anti-gaming scorecards, the epic Markdown
renderer, the analytical tables (module health, routing outcomes, co-change
pairs), and empirical Laya weight calibration.  All SQL lives here as clean
multi-line literals so identifiers are never split mid-word.
"""

from __future__ import annotations

import argparse
import dataclasses
import itertools
import json
import subprocess
import sys
from pathlib import Path
from typing import Any

import duckdb
import jsonschema

from hkit_data.medallion import (
    DEFAULT_CORPUS_ROOT,
    DEFAULT_OUTPUT_DIR,
    DEFAULT_SCHEMAS_DIR,
    _collapse_ws,
    _contains_unredacted_secret,
    compute_table_checksum,
    run_medallion,
)


def _copy_sql(sql: str, dest: Path, conn: duckdb.DuckDBPyConnection) -> None:
    """Materialize a SQL query as a Parquet file via DuckDB ``COPY``."""
    dest.parent.mkdir(parents=True, exist_ok=True)
    conn.execute(f"COPY ({sql}) TO '{dest.as_posix()}' (FORMAT PARQUET)")


# --- Module health & routing SQL -------------------------------------------
# ``{0}`` is the quoted Silver Parquet path, injected via str.format.
# A doubled ``{{`` is required for any literal brace in the SQL.
_MH_SQL = """
WITH tagged AS (
    SELECT s.source_type, cf.file AS module_key,
           s.pain_score, s.error_count, s.thrash_count, s.deny_count,
           s.user_correction_count, s.rework_count
    FROM read_parquet({0}) s
    JOIN commit_files cf ON s.record_id = cf.record_id AND s.source_type = 'git_commit'
)
SELECT module_key, source_type,
       COUNT(*)::BIGINT AS record_count,
       SUM(pain_score)::BIGINT AS total_pain_score,
       ROUND(AVG(pain_score), 2)::DOUBLE AS avg_pain_score,
       SUM(error_count)::BIGINT AS total_errors,
       SUM(thrash_count)::BIGINT AS total_thrash,
       SUM(deny_count)::BIGINT AS total_denies,
       SUM(user_correction_count)::BIGINT AS total_user_corrections,
       SUM(rework_count)::BIGINT AS total_rework,
       ROUND((SUM(error_count) + SUM(thrash_count) + SUM(rework_count))::DOUBLE
             / GREATEST(COUNT(*), 1), 3)::DOUBLE AS defect_density,
       (SUM(pain_score) + SUM(thrash_count) * 3 + SUM(rework_count) * 4
        + SUM(deny_count) * 2)::BIGINT AS token_tax_index
FROM tagged
GROUP BY module_key, source_type
ORDER BY token_tax_index DESC, module_key ASC, source_type ASC
"""

_ROUTING_SQL = """
WITH sessions AS (
    SELECT CASE
               WHEN starts_with(model, '{{') AND json_valid(model)
                   THEN coalesce(nullif(json_extract_string(model, '$.providerID'), ''), 'unknown')
                        || '/' || CASE
                            WHEN contains(coalesce(json_extract_string(model, '$.id'), ''), '/')
                                THEN json_extract_string(model, '$.id')
                            ELSE coalesce(nullif(json_extract_string(model, '$.id'), ''), 'unknown')
                        END
               ELSE model
           END AS model_slug,
           agent, content_redacted, deny_count, pain_score, thrash_count
    FROM read_parquet({0})
    WHERE source_type IN ('opencode_session', 'claude_session', 'agy_session', 'pi_session')
), agg AS (
    SELECT model_slug, agent,
           COUNT(*)::BIGINT AS total_sessions,
           SUM(CASE WHEN NOT (content_redacted ILIKE '%outcome=failed%'
                              OR deny_count > 0) THEN 1 ELSE 0 END)::BIGINT AS success_sessions,
           SUM(CASE WHEN (content_redacted ILIKE '%outcome=failed%'
                         OR deny_count > 0) THEN 1 ELSE 0 END)::BIGINT AS failed_sessions,
           SUM(CASE WHEN (content_redacted ILIKE '%404%'
                         OR content_redacted ILIKE '%not found%'
                         OR content_redacted ILIKE '%non 2xx%') THEN 1 ELSE 0 END)::BIGINT
               AS http_404_count,
           ROUND(AVG(pain_score), 2)::DOUBLE AS avg_pain_score,
           ROUND(AVG(thrash_count), 2)::DOUBLE AS avg_thrash_count
    FROM sessions GROUP BY model_slug, agent
)
SELECT model_slug, agent, total_sessions, success_sessions, failed_sessions,
       http_404_count, avg_pain_score, avg_thrash_count,
       GREATEST(0, LEAST(10000, CAST(ROUND(10000.0 * success_sessions
                       / GREATEST(total_sessions, 1)) AS INTEGER)))::INTEGER AS hit_rate_bps,
       CASE WHEN lower(model_slug) LIKE '%flash%'
                  OR lower(model_slug) LIKE '%free%'
                  OR lower(model_slug) LIKE '%coder%'
            THEN 'bulk_coder' ELSE 'frontier_reasoner' END AS recommended_pool
FROM agg
ORDER BY total_sessions DESC, hit_rate_bps DESC, model_slug ASC, agent ASC
"""

# Shard export SQL.  Each shard UNION ALLs source-type slices; ``{0}`` is the
# quoted path of the Gold signals Parquet, substituted via str.format.
_SHARD_A_SQL = """
(SELECT record_id AS ref, source_type, title, pain_score,
        substr(content_redacted, 1, 1000) AS excerpt
 FROM read_parquet({0})
 WHERE source_type = 'feedback_ledger'
 ORDER BY record_id LIMIT 70)
UNION ALL
(SELECT record_id, source_type, title, pain_score,
        substr(content_redacted, 1, 2500)
 FROM read_parquet({0})
 WHERE source_type = 'governance_doc'
 ORDER BY record_id LIMIT 5)
UNION ALL
(SELECT record_id, source_type, title, pain_score,
        substr(content_redacted, 1, 800)
 FROM read_parquet({0})
 WHERE source_type = 'git_commit'
 ORDER BY pain_score DESC, record_id LIMIT 45)
UNION ALL
(SELECT record_id, source_type, title, pain_score,
        substr(content_redacted, 1, 1500)
 FROM read_parquet({0})
 WHERE source_type = 'opencode_session'
 ORDER BY pain_score DESC, record_id LIMIT 25)
"""

_SHARD_B_SQL = """
(SELECT record_id AS ref, source_type, title, pain_score,
        substr(content_redacted, 1, 1500) AS excerpt
 FROM read_parquet({0})
 WHERE source_type = 'claude_session'
 ORDER BY pain_score DESC, record_id LIMIT 35)
UNION ALL
(SELECT record_id, source_type, title, pain_score,
        substr(content_redacted, 1, 1500)
 FROM read_parquet({0})
 WHERE source_type = 'opencode_session'
 ORDER BY pain_score DESC, record_id OFFSET 25 LIMIT 30)
UNION ALL
(SELECT record_id, source_type, title, pain_score,
        substr(content_redacted, 1, 800)
 FROM read_parquet({0})
 WHERE source_type = 'git_commit'
 ORDER BY pain_score DESC, record_id OFFSET 45 LIMIT 30)
"""


# --- Gold analytical tables ------------------------------------------------
def _fix_commit_files(repo_dir: Path) -> list[tuple[str, set[str]]]:
    """Return (full sha, files) per fix/revert commit in git log order."""
    if not (repo_dir / ".git").exists():
        return []
    proc = subprocess.run(
        [
            "git",
            "-C",
            str(repo_dir),
            "-c",
            "core.quotePath=false",
            "log",
            "--grep=^(fix|revert)",
            "-i",
            "--extended-regexp",
            "--name-only",
            "--format=COMMIT:%H",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        return []
    commits: list[tuple[str, set[str]]] = []
    sha, files = "", set[str]()
    for raw_line in proc.stdout.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        if line.startswith("COMMIT:"):
            if sha:
                commits.append((sha, files))
            sha, files = line[len("COMMIT:") :], set()
        else:
            files.add(line)
    if sha:
        commits.append((sha, files))
    return commits


def _tracked_files(repo_dir: Path) -> set[str]:
    """Return HEAD-tracked paths verbatim; ls-files -z needs no quote decoding."""
    if not (repo_dir / ".git").exists():
        return set()
    proc = subprocess.run(
        ["git", "-C", str(repo_dir), "ls-files", "-z"],
        capture_output=True,
        text=True,
        check=False,
    )
    return {p for p in proc.stdout.split("\0") if p} if proc.returncode == 0 else set()


def build_module_health(
    silver_parquet: Path,
    output_dir: Path = DEFAULT_OUTPUT_DIR,
    repo_dir: Path = DEFAULT_CORPUS_ROOT,
) -> dict[str, Any]:
    """Write the Gold module-health table keyed on files touched by fix commits."""
    dest = output_dir / "gold/module_health.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    tracked = _tracked_files(repo_dir)
    seen: set[tuple[str, str]] = set()
    rows: list[tuple[str, str]] = []
    for sha, files in _fix_commit_files(repo_dir):
        if len(files) > 25:
            continue
        record_id = "git:" + sha[:12]
        for file in files:
            pair = (record_id, file)
            if file in tracked and pair not in seen:
                seen.add(pair)
                rows.append(pair)
    with duckdb.connect() as conn:
        conn.execute("CREATE TABLE commit_files (record_id VARCHAR, file VARCHAR)")
        if rows:
            conn.executemany("INSERT INTO commit_files VALUES (?, ?)", rows)
        _copy_sql(_MH_SQL.format(repr(silver_parquet.as_posix())), dest, conn)
    count, sum_hash = compute_table_checksum(dest)
    return {"path": str(dest), "rows": count, "sum_hash": sum_hash}


def build_routing_outcomes(
    silver_parquet: Path, output_dir: Path = DEFAULT_OUTPUT_DIR
) -> dict[str, Any]:
    """Write the Gold routing-outcome table from Silver session records."""
    dest = output_dir / "gold/routing_outcomes.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        _copy_sql(_ROUTING_SQL.format(repr(silver_parquet.as_posix())), dest, conn)
        total_sessions_sum = conn.execute(
            "SELECT COALESCE(SUM(total_sessions), 0)::BIGINT FROM read_parquet(?)",
            [str(dest)],
        ).fetchone()[0]
    count, sum_hash = compute_table_checksum(dest)
    return {
        "path": str(dest),
        "rows": count,
        "total_sessions": int(total_sessions_sum),
        "sum_hash": sum_hash,
    }


def _count_co_change_pairs(files: set[str], pair_counts: dict[tuple[str, str], int]) -> None:
    """Accumulate co-change pairs for a commit's file set, bounded at 25 files."""
    if len(files) > 25:
        return
    for file_a, file_b in itertools.combinations(sorted(files), 2):
        if file_a < file_b:
            pair_counts[(file_a, file_b)] = pair_counts.get((file_a, file_b), 0) + 1


def build_co_change_pairs(
    repo_dir: Path = DEFAULT_CORPUS_ROOT, output_dir: Path = DEFAULT_OUTPUT_DIR
) -> dict[str, Any]:
    """Write the Gold co-change-pair table from fix/revert git history."""
    dest = output_dir / "gold/co_change_pairs.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    pair_counts: dict[tuple[str, str], int] = {}
    for _, files in _fix_commit_files(repo_dir):
        _count_co_change_pairs(files, pair_counts)
    with duckdb.connect() as conn:
        conn.execute("CREATE TABLE pairs (file_a VARCHAR, file_b VARCHAR, co_change_count BIGINT)")
        rows = [
            (a, b, c)
            for (a, b), c in sorted(
                pair_counts.items(), key=lambda kv: (-kv[1], kv[0][0], kv[0][1])
            )
        ]
        if rows:
            conn.executemany("INSERT INTO pairs VALUES (?, ?, ?)", rows)
        conn.execute(
            f"COPY (SELECT * FROM pairs ORDER BY co_change_count DESC, file_a ASC, file_b ASC) "
            f"TO '{dest.as_posix()}' (FORMAT PARQUET)"
        )
    count, sum_hash = compute_table_checksum(dest)
    return {"path": str(dest), "rows": count, "sum_hash": sum_hash}


# --- Citation validation & mining-shard export ----------------------------
def validate_mining_candidate(
    candidate: dict[str, Any], silver_parquet: Path, schema_path: Path
) -> tuple[bool, list[str]]:
    """Validate a mining candidate against its schema, redaction, and citations."""
    errors: list[str] = []
    try:
        jsonschema.validate(
            instance=candidate,
            schema=json.loads(schema_path.read_text(encoding="utf-8")),
        )
    except jsonschema.ValidationError as exc:
        return False, [f"schema error: {exc.message}"]
    if _contains_unredacted_secret(json.dumps(candidate)):
        errors.append("candidate contains unredacted secret or PII")
    with duckdb.connect() as conn:
        refs = [c["ref"] for c in candidate["citations"]]
        ph = ", ".join(["?"] * len(refs))
        rows = conn.execute(
            f"SELECT record_id, content_redacted FROM read_parquet(?) WHERE record_id IN ({ph})",
            [str(silver_parquet), *refs],
        ).fetchall()
    by_ref = {r[0]: _collapse_ws(r[1]) for r in rows}
    for idx, cit in enumerate(candidate["citations"]):
        ref, quote = cit["ref"], _collapse_ws(cit["verbatim_quote"])
        if ref not in by_ref:
            errors.append(f"citation[{idx}]: unknown ref {ref!r}")
        elif quote not in by_ref[ref]:
            errors.append(f"citation[{idx}]: verbatim_quote not found in {ref!r}")
    return (not errors), errors


def export_mining_shards(output_dir: Path = DEFAULT_OUTPUT_DIR) -> dict[str, Any]:
    """Split Gold signals into two bounded jsonl-ready shards for mining."""
    gold_path = output_dir / "gold/session_signals.parquet"
    batches_dir = output_dir / "batches"
    batches_dir.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        q = repr(gold_path.as_posix())
        rows_a = conn.execute(_SHARD_A_SQL.format(q)).fetchall()
        rows_b = conn.execute(_SHARD_B_SQL.format(q)).fetchall()

    def to_dicts(rows: list[tuple[Any, ...]]) -> list[dict[str, Any]]:
        return [
            {
                "ref": r[0],
                "source_type": r[1],
                "title": r[2],
                "pain_score": int(r[3]),
                "excerpt": r[4],
            }
            for r in rows
        ]

    data_a, data_b = to_dicts(rows_a), to_dicts(rows_b)
    (batches_dir / "shard_a.json").write_text(json.dumps(data_a, indent=2), encoding="utf-8")
    (batches_dir / "shard_b.json").write_text(json.dumps(data_b, indent=2), encoding="utf-8")
    return {"shard_a": len(data_a), "shard_b": len(data_b)}


def write_learnings_catalog(
    candidates: list[dict[str, Any]], output_dir: Path = DEFAULT_OUTPUT_DIR
) -> Path:
    """Write the accepted mining candidates to the Gold learnings catalog."""
    dest = output_dir / "gold/learnings_catalog.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        conn.execute(
            "CREATE TABLE catalog (candidate_id VARCHAR, pain_category VARCHAR, "
            "scope_classification VARCHAR, severity VARCHAR, frequency_count INTEGER, "
            "title VARCHAR, summary VARCHAR, proposed_mitigation VARCHAR, "
            "citation_refs VARCHAR, citations_json VARCHAR)"
        )
        rows = [
            (
                c["candidate_id"],
                c["pain_category"],
                c["scope_classification"],
                c["severity"],
                int(c["frequency_count"]),
                c["title"],
                c["summary"],
                c["proposed_mitigation"],
                ",".join(cit["ref"] for cit in c["citations"]),
                json.dumps(c["citations"]),
            )
            for c in candidates
        ]
        if rows:
            conn.executemany("INSERT INTO catalog VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", rows)
        conn.execute(
            f"COPY (SELECT * FROM catalog ORDER BY severity ASC, frequency_count DESC) "
            f"TO '{dest.as_posix()}' (FORMAT PARQUET)"
        )
    return dest


# --- Anti-gaming scorecards & epic rendering ------------------------------
def score_report(report: dict[str, Any], pass_threshold: float) -> dict[str, Any]:
    """Apply deterministic hard-gate/pillar scoring to a task or epic report."""
    gates, pillars = report["hard_gates"], report["pillars"]
    p0f = sum(g["tier"] == "P0" and g["status"] == "FAIL" for g in gates)
    p0u = sum(g["tier"] == "P0" and g["status"] == "UNKNOWN" for g in gates)
    p1open = sum(g["tier"] == "P1" and g["status"] != "PASS" for g in gates)
    total_w = sum(float(p["weight"]) for p in pillars) or 1.0
    known_w = sum(float(p["weight"]) for p in pillars if p["score"] is not None)

    def sv(hi: float) -> float:
        return round(
            sum(
                float(p["weight"]) * (float(p["score"]) if p["score"] is not None else hi)
                for p in pillars
            )
            / total_w,
            2,
        )

    s_min, s_max, cov = sv(0.0), sv(100.0), round(known_w / total_w, 4)
    if p0f:
        verdict, eff, grade = "FAIL", min(s_min, 49.0), "F"
    elif p0u:
        verdict, eff, grade = "INCOMPLETE", min(s_min, 59.0), "F"
    elif cov < 0.80:
        verdict, eff, grade = "INCOMPLETE", min(s_min, 69.0), "D"
    elif p1open:
        verdict, eff, grade = "WARN", min(s_min, 79.0), "C"
    else:
        eff = s_min
        verdict = "PASS" if eff >= pass_threshold else "WARN"
        grade = "A" if eff >= 90 else "B" if eff >= 80 else "C" if eff >= 70 else "D"
    return {
        **report,
        "verdict": verdict,
        "effective_score": eff,
        "grade": grade,
        "score_interval": [s_min, s_max],
        "evidence_coverage": cov,
    }


def render_epic_markdown(epic: dict[str, Any]) -> str:
    """Render a scored epic report as a Markdown table document."""
    iv, cov = epic["score_interval"], epic["evidence_coverage"]
    out = [
        f"# EpicReport — `{epic['epic_id']}`",
        "",
        f"- **Git SHA:** `{epic['git_sha']}`",
        f"- **Verdict:** **{epic['verdict']}** | **Score:** `{epic['effective_score']}` "
        f"(`{epic['grade']}`)",
        f"- **Score Interval:** `{iv}` | **Evidence Coverage:** `{cov}`",
        f"- **Top Findings:** `{epic['top_findings_path']}`",
        "",
        "## Hard Gates",
        "| Gate | Tier | Status | Evidence |",
        "| :--- | :---: | :---: | :--- |",
    ]
    out += [
        f"| `{g['id']}` | {g['tier']} | **{g['status']}** | {g['evidence']} |"
        for g in epic["hard_gates"]
    ]
    out += [
        "",
        "## Pillars",
        "| Pillar | Weight | Score | Status | Notes |",
        "| :--- | :---: | :---: | :---: | :--- |",
    ]
    out += [
        f"| `{p['id']}` | {p['weight']} | {p['score']} | {p['status']} | {p['notes']} |"
        for p in epic["pillars"]
    ]
    out += [
        "",
        "## Task Reports",
        "| Task | Verdict | Score | Grade | Gate 0/1/2 |",
        "| :--- | :---: | :---: | :---: | :---: |",
    ]
    for t in epic["task_reports"]:
        sa = t["subtraction_audit"]
        gates = f"{sa['gate0_pass']}/{sa['gate1_pass']}/{sa['gate2_pass']}"
        out.append(
            f"| `{t['task_id']}` | **{t['verdict']}** | {t['effective_score']} "
            f"| {t['grade']} | `{gates}` |"
        )
    out += [
        "",
        "## Receipts",
        *[
            f"- `{r['id']}` (`exit {r['exit_code']}` @ `{r['git_sha'][:7]}`): "
            f"`{r['command']}` — {r['summary']}"
            for r in epic["receipts"]
        ],
        "",
        "## Subtraction Summary",
        epic["subtraction_summary"],
    ]
    return "\n".join(out) + "\n"


def _load_candidates(path: Path) -> list[dict[str, Any]]:
    """Load a candidate list from either a bare list or a wrapped object."""
    raw = json.loads(path.read_text(encoding="utf-8"))
    if isinstance(raw, list):
        return raw
    if isinstance(raw, dict) and isinstance(raw.get("candidates"), list):
        return raw["candidates"]
    raise ValueError("expected JSON list or {'candidates': [...]}")


# --- Empirical Laya weight calibration ------------------------------------
def _rate_to_bps(rate: float, total_rate: float) -> int:
    """Map an empirical per-session rate to a bps weight in ``[350, 500]``.

    The floor keeps every isolated signal meaningful (and rework strictly
    positive); the spread rewards signals that dominate the empirical share.
    """
    if total_rate <= 0:
        return 350
    share = max(0.0, rate) / total_rate
    return 350 + int(round(150.0 * share))


def build_laya_calibration(output_dir: Path = DEFAULT_OUTPUT_DIR) -> dict[str, Any]:
    """Calibrate escalate-only Laya weights from real Gold session/routing data.

    Per-session error, thrash, deny, and rework rates come from ``session_signals``
    (preferring session-typed rows), cross-checked against ``routing_outcomes``
    for volume and failure pressure.  ``sample_size`` reflects real routing or
    session volume.  All four weights are positive integers in ``[350, 500]``
    with error as the largest isolated weight, so the escalation threshold of
    twice that maximum is crossed by two errors (or a combined signal burst)
    but never by a single isolated error.
    """
    routing = output_dir / "gold/routing_outcomes.parquet"
    signals = output_dir / "gold/session_signals.parquet"
    sample_size = 0
    rates = {"error": 0.0, "thrash": 0.0, "deny": 0.0, "rework": 0.0}
    session_query = (
        "SELECT COUNT(*), COALESCE(AVG(error_count), 0), COALESCE(AVG(thrash_count), 0), "
        "COALESCE(AVG(deny_count), 0), COALESCE(AVG(rework_count), 0) FROM read_parquet(?)"
    )
    with duckdb.connect() as conn:
        if signals.exists():
            row = conn.execute(
                session_query
                + " WHERE source_type IN ('opencode_session', 'claude_session', 'agy_session', "
                "'pi_session')",
                [str(signals)],
            ).fetchone()
            if not row or row[0] == 0:
                row = conn.execute(session_query, [str(signals)]).fetchone()
            if row and row[0]:
                sample_size = int(row[0])
                for key, value in zip(("error", "thrash", "deny", "rework"), row[1:5], strict=True):
                    rates[key] = float(value)
        if routing.exists():
            row = conn.execute(
                "SELECT COALESCE(SUM(total_sessions), 0), COALESCE(SUM(failed_sessions), 0), "
                "COALESCE(AVG(avg_thrash_count), 0), COALESCE(AVG(http_404_count), 0) "
                "FROM read_parquet(?)",
                [str(routing)],
            ).fetchone()
            total, failed = int(row[0]), int(row[1])
            fail_rate = failed / total if total else 0.0
            sample_size = max(sample_size, total)
            # Routing is the authoritative cross-check: take the stronger of
            # the session-derived and routing-derived empirical rates.  Rework
            # is driven by the failed-session share when only routing exists.
            rates["error"] = max(rates["error"], fail_rate)
            rates["thrash"] = max(rates["thrash"], float(row[2]) / 10.0)
            rates["deny"] = max(rates["deny"], float(row[3]) / 10.0)
            rates["rework"] = max(rates["rework"], fail_rate)

    total_rate = sum(rates.values())
    weights = {key: _rate_to_bps(rate, total_rate) for key, rate in rates.items()}
    # Error is the anchor isolated event: it must be the largest single weight
    # so two errors reach the threshold while one stays strictly below it.
    weights["error"] = max(weights.values())
    payload: dict[str, Any] = {
        "mode": "escalate_only",
        "sample_size": sample_size,
        "escalate_threshold_bps": 2 * max(weights.values()),
    }
    for key in ("error", "thrash", "deny", "rework"):
        payload[key + "_weight"] = payload[key + "_weight_bps"] = weights[key]
    for name in ("laya_weights.json", "laya_calibration.json"):
        dest = output_dir / "gold" / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    return payload


# --- Command-line dispatch --------------------------------------------------
def _build_parser() -> argparse.ArgumentParser:
    """Build the ``hkit-medallion`` CLI argument parser."""
    parser = argparse.ArgumentParser(prog="hkit-medallion")
    sub = parser.add_subparsers(dest="cmd", required=True)
    run = sub.add_parser("run")
    run.add_argument("--all-projects", action="store_true")
    run.add_argument("--project-filter", default="alti")
    run.add_argument("--project-name", default=None)
    run.add_argument("--out-dir", default=str(DEFAULT_OUTPUT_DIR))
    run.add_argument("--hkit-storage", default=None)
    run.add_argument("--repo-dir", default=None)
    sub.add_parser("export-shards")
    sub.add_parser("laya-calibrate").add_argument("--out-dir", default=str(DEFAULT_OUTPUT_DIR))
    silver = str(DEFAULT_OUTPUT_DIR / "silver/records.parquet")
    mh = sub.add_parser("module-health")
    mh.add_argument("--silver", default=silver)
    mh.add_argument("--repo-dir", default=str(DEFAULT_CORPUS_ROOT))
    mh.add_argument("--out-dir", default=str(DEFAULT_OUTPUT_DIR))
    ro = sub.add_parser("routing-outcomes")
    ro.add_argument("--silver", default=silver)
    ro.add_argument("--repo-dir", default=str(DEFAULT_CORPUS_ROOT))
    ro.add_argument("--out-dir", default=str(DEFAULT_OUTPUT_DIR))
    val = sub.add_parser("validate-candidates")
    val.add_argument("files", nargs="+")
    val.add_argument("--silver", default=silver)
    val.add_argument("--schema", default=str(DEFAULT_SCHEMAS_DIR / "mining_candidate.schema.json"))
    val.add_argument("--strict", action="store_true", help="Exit 1 if any candidate fails")
    red = sub.add_parser("reduce")
    red.add_argument("files", nargs="+")
    red.add_argument("--silver", default=silver)
    red.add_argument("--schema", default=str(DEFAULT_SCHEMAS_DIR / "mining_candidate.schema.json"))
    rep = sub.add_parser("score-epic")
    rep.add_argument("epic_json")
    rep.add_argument("--out-json", required=True)
    rep.add_argument("--out-md", required=True)
    rep.add_argument("--schemas", default=str(DEFAULT_SCHEMAS_DIR))
    return parser


def _score_epic_command(args: argparse.Namespace) -> int:
    """Validate and render an epic scorecard from a task-report bundle."""
    from referencing import Registry, Resource

    raw = json.loads(Path(args.epic_json).read_text(encoding="utf-8"))
    raw["task_reports"] = [score_report(t, 75.0) for t in raw["task_reports"]]
    scored = score_report(raw, 80.0)
    sd = Path(args.schemas)
    epic_schema = json.loads((sd / "epic_report.schema.json").read_text("utf-8"))
    task_schema = json.loads((sd / "task_report.schema.json").read_text("utf-8"))
    reg = Registry().with_resources(
        [
            ("task_report.schema.json", Resource.from_contents(task_schema)),
            (task_schema["$id"], Resource.from_contents(task_schema)),
        ]
    )
    jsonschema.Draft202012Validator(epic_schema, registry=reg).validate(scored)
    Path(args.out_json).parent.mkdir(parents=True, exist_ok=True)
    Path(args.out_json).write_text(json.dumps(scored, indent=2), encoding="utf-8")
    Path(args.out_md).write_text(render_epic_markdown(scored), encoding="utf-8")
    print(json.dumps({"verdict": scored["verdict"], "score": scored["effective_score"]}))
    return 0


def run_cli(argv: list[str] | None = None) -> int:
    """Parse ``argv`` and dispatch a reporting/ETL subcommand; return exit code."""
    args = _build_parser().parse_args(argv)
    if args.cmd == "run":
        from hkit_data.bronze_jail import enter_jail
        from hkit_data.medallion import BronzeConfig

        overrides: dict[str, Any] = {}
        if args.repo_dir:
            repo_dir = Path(args.repo_dir)
            overrides = {
                "alti_repo_dir": repo_dir,
                "feedback_ledger_path": repo_dir / "harness/governance/feedback_ledger.jsonl",
                "governance_dir": repo_dir / "harness/governance",
            }
        cfg = BronzeConfig(
            output_dir=Path(args.out_dir),
            project_filter=args.project_filter,
            project_name=args.project_name,
            all_projects=args.all_projects,
            hkit_storage_dir=Path(args.hkit_storage) if args.hkit_storage else None,
            **overrides,
        )
        state = enter_jail(cfg, argv if argv is not None else sys.argv[1:])
        out = run_medallion(dataclasses.replace(cfg, bronze_jail=state))
        print(json.dumps(out, indent=2))
        return 0
    if args.cmd == "laya-calibrate":
        out = build_laya_calibration(Path(args.out_dir))
        print(json.dumps(out, indent=2))
        return 0
    if args.cmd == "export-shards":
        print(json.dumps(export_mining_shards(), indent=2))
        return 0
    if args.cmd == "module-health":
        out = build_module_health(Path(args.silver), Path(args.out_dir), Path(args.repo_dir))
        print(json.dumps(out, indent=2))
        return 0
    if args.cmd == "routing-outcomes":
        out_dir = Path(args.out_dir)
        print(
            json.dumps(
                {
                    "routing_outcomes": build_routing_outcomes(Path(args.silver), out_dir),
                    "co_change_pairs": build_co_change_pairs(Path(args.repo_dir), out_dir),
                },
                indent=2,
            )
        )
        return 0
    if args.cmd in ("validate-candidates", "reduce"):
        silver_p, schema_p = Path(args.silver), Path(args.schema)
        accepted, rejected = [], []
        for f in args.files:
            for cand in _load_candidates(Path(f)):
                ok, errs = validate_mining_candidate(cand, silver_p, schema_p)
                (accepted if ok else rejected).append(
                    cand if ok else {"candidate_id": cand.get("candidate_id"), "errors": errs}
                )
        if args.cmd == "reduce":
            dest = write_learnings_catalog(accepted, silver_p.parent.parent)
            print(
                json.dumps(
                    {
                        "accepted": len(accepted),
                        "rejected": len(rejected),
                        "rejections": rejected,
                        "catalog": str(dest),
                    },
                    indent=2,
                )
            )
            return 0 if accepted else 1
        print(
            json.dumps(
                {"accepted": len(accepted), "rejected": len(rejected), "rejections": rejected},
                indent=2,
            )
        )
        return 1 if (args.strict and (rejected or not accepted)) else 0
    if args.cmd == "score-epic":
        return _score_epic_command(args)
    return 2
