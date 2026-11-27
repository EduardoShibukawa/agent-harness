"""Minimal Medallion ETL (Bronze RO -> Silver -> Gold), citation validator, and reports."""

from __future__ import annotations

import json
import re
import subprocess
import sys
from dataclasses import dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

import duckdb
from pydantic import BaseModel, ConfigDict, Field

from hkit_data.connectors import (
    _ingest_antigravity_sessions,
    _ingest_claude_sessions,
    _ingest_hkit_telemetry,
    _ingest_opencode_db,
    _ingest_pi_sessions,
)

_REPO_ROOT = Path(__file__).resolve().parents[3]
DEFAULT_CORPUS_ROOT = Path("/Users/shibuka/orca/workspaces/alti/grouper")
DEFAULT_OPENCODE_DB = Path.home() / ".local/share/opencode/opencode.db"
DEFAULT_CLAUDE_PROJECTS = Path.home() / ".claude/projects"
DEFAULT_AGY_BRAIN = Path.home() / ".gemini/antigravity-cli/brain"
DEFAULT_PI_SESSIONS = Path.home() / ".pi/agent/sessions"
DEFAULT_OUTPUT_DIR = _REPO_ROOT / ".storage/medallion"


def default_schema_dir(module_file: str | Path = __file__) -> Path:
    """Prefer the checkout schemas; an installed wheel carries them beside this module."""
    path = Path(module_file).resolve()
    checkout_schemas = path.parents[3] / "schemas"
    return checkout_schemas if checkout_schemas.is_dir() else path.parent / "_schemas"


DEFAULT_SCHEMAS_DIR = default_schema_dir()
EPOCH0 = "1970-01-01T00:00:00Z"
_SECRETS = [
    (re.compile(r"sk-[A-Za-z0-9_\-]{10,}"), "[REDACTED_API_KEY]"),
    (re.compile(r"ghp_[A-Za-z0-9_\-]{10,}"), "[REDACTED_GITHUB_TOKEN]"),
    (re.compile(r"(?i)\bBearer\s+[A-Za-z0-9._\-+/=]{8,}"), "Bearer [REDACTED_TOKEN]"),
    (
        re.compile(
            r"(?i)\b(api[_-]?key|token|secret|password|passwd|cookie|session_id|authorization)"
            r"\s*([:=])\s*['\"]?[A-Za-z0-9._\-+/=]{6,}['\"]?"
        ),
        r"\1\2[REDACTED_SECRET]",
    ),
    (re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}"), "[REDACTED_EMAIL]"),
    (re.compile(r"(?<![A-Za-z0-9_./-])[A-Za-z0-9+/]{257,}={0,2}"), "[TRUNCATED_BLOB]"),
    (re.compile(r"(?<![0-9a-fA-F])[0-9a-fA-F]{257,}(?![0-9a-fA-F])"), "[TRUNCATED_BLOB]"),
]
_CORRECTION = re.compile(
    r"(?i)\b(wrong|instead|revert|stop|errado|não|nao|corrija|faltou|esquec|por que|why did you|"
    r"do not|don't|never|proibido)\b"
)
# Mechanical deny signals are unambiguous and safe on any text. The bare words
# `bypasses|forbidden|denied` are NOT: assistant prose such as "forbidden by the
# brief" is ordinary narration, not a tool denial. Those prose words only count
# when tied to an explicit hook/tool/gate/policy denial frame.
_DENY = re.compile(
    r"(?i)(blocked:|permission denied|exit code 2|exit 2|hook error|atr-d01|eacces|"
    r"(?:hook|tool|gate|policy|permission)\s+\w*\s*(?:bypasses|forbidden|denied)|"
    r"(?:bypasses|forbidden|denied)\s+by\s+(?:the\s+)?(?:hook|tool|gate|guard))"
)


def deny_signal(text: str) -> bool:
    """True when *text* contains a real denial, not prose that merely mentions one.

    Centralizes the `_DENY` match so every Bronze connector classifies denials the
    same way. Tool-result / error text is the normal source; assistant narration
    that says a path is "forbidden by the brief" must not inflate ``deny_count``.
    """
    return bool(_DENY.search(text))


_ERROR = re.compile(
    r"(?i)(traceback|assertionerror|syntaxerror|typeerror|sqlite3\.operationalerror|"
    r"non 2xx|failed|error:|exception)"
)


@dataclass(frozen=True)
class BronzeConfig:
    feedback_ledger_path: Path = DEFAULT_CORPUS_ROOT / "harness/governance/feedback_ledger.jsonl"
    governance_dir: Path = DEFAULT_CORPUS_ROOT / "harness/governance"
    alti_repo_dir: Path = DEFAULT_CORPUS_ROOT
    opencode_db_path: Path = DEFAULT_OPENCODE_DB
    claude_projects_dir: Path = DEFAULT_CLAUDE_PROJECTS
    claude_glob_pattern: str | None = None
    agy_brain_dir: Path = DEFAULT_AGY_BRAIN
    pi_sessions_dir: Path = DEFAULT_PI_SESSIONS
    hkit_storage_dir: Path | None = None
    project_filter: str | None = "alti"
    all_projects: bool = False
    output_dir: Path = DEFAULT_OUTPUT_DIR
    schemas_dir: Path = DEFAULT_SCHEMAS_DIR
    project_name: str | None = None
    bronze_jail: str = "none"


def _project_output_dir(base: Path, project_name: str | None) -> Path:
    """Resolve the derived output root; None/blank keeps the legacy flat layout."""
    if not project_name or not project_name.strip():
        return base
    safe = re.sub(r"[^A-Za-z0-9._-]+", "-", project_name.strip()).strip(".-") or "default"
    return base / "projects" / safe


class SilverRecord(BaseModel):
    model_config = ConfigDict(extra="forbid")
    record_id: str
    source_type: str
    session_id: str
    timestamp_utc: str
    agent: str
    model: str
    title: str
    content_redacted: str
    error_count: int = Field(ge=0)
    thrash_count: int = Field(ge=0)
    deny_count: int = Field(ge=0)
    user_correction_count: int = Field(ge=0)
    rework_count: int = Field(ge=0)
    pain_score: int = Field(ge=0)
    redaction_count: int = Field(ge=0)


class QuarantineRecord(BaseModel):
    model_config = ConfigDict(extra="forbid")
    raw_id: str
    source_type: str
    timestamp_utc: str
    error_reason: str
    raw_excerpt_redacted: str


def redact_text(text: str) -> tuple[str, int]:
    if not text:
        return "", 0
    total, out = 0, text
    for pattern, repl in _SECRETS:
        out, count = pattern.subn(repl, out)
        total += count
    return out, total


def _contains_unredacted_secret(text: str) -> bool:
    return any(p.search(text) for p, _ in _SECRETS[:5])


def _count_redactions(text: str) -> int:
    """Count redaction/ellipsis markers present in an input slice."""
    return text.count("[REDACTED_") + text.count("[TRUNCATED_BLOB]")


def _epoch_ms_to_utc(ms: Any) -> str:
    if isinstance(ms, (int, float)) and ms > 0:
        sec = ms / 1000.0 if ms > 1e11 else float(ms)
        return datetime.fromtimestamp(sec, tz=UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
    return EPOCH0


def _normalize_iso_utc(raw: str | None) -> str:
    if not raw:
        return EPOCH0
    try:
        return (
            datetime.fromisoformat(raw.replace("Z", "+00:00"))
            .astimezone(UTC)
            .strftime("%Y-%m-%dT%H:%M:%SZ")
        )
    except ValueError:
        return EPOCH0


def _collapse_ws(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


def _make_record(
    rid: str,
    stype: str,
    sid: str,
    ts: str,
    agent: str,
    model: str,
    title: str,
    content: str,
    *,
    error_count: int = 0,
    thrash_count: int = 0,
    deny_count: int = 0,
    user_correction_count: int = 0,
    rework_count: int = 0,
    base_pain: int = 0,
    max_chars: int = 24000,
) -> SilverRecord:
    title_slice, content_slice = title[:300], content[:max_chars]
    ct, r1 = redact_text(title_slice)
    cr, r2 = redact_text(content_slice)
    redaction_count = r1 + r2 + _count_redactions(title_slice) + _count_redactions(content_slice)
    pain = (
        base_pain
        + error_count * 2
        + thrash_count * 3
        + deny_count * 4
        + user_correction_count * 4
        + rework_count * 2
    )
    return SilverRecord(
        record_id=rid,
        source_type=stype,
        session_id=sid,
        timestamp_utc=ts,
        agent=agent,
        model=model,
        title=ct,
        content_redacted=cr,
        error_count=error_count,
        thrash_count=thrash_count,
        deny_count=deny_count,
        user_correction_count=user_correction_count,
        rework_count=rework_count,
        pain_score=pain,
        redaction_count=redaction_count,
    )


def _make_quarantine(
    raw_id: str,
    stype: str,
    ts: str,
    error_reason: str,
    raw_excerpt: str,
) -> QuarantineRecord:
    reason, _ = redact_text(error_reason[:500])
    excerpt, _ = redact_text(raw_excerpt[:1000])
    return QuarantineRecord(
        raw_id=raw_id,
        source_type=stype,
        timestamp_utc=ts,
        error_reason=reason,
        raw_excerpt_redacted=excerpt,
    )


def _ingest_feedback_ledger(
    path: Path,
    silver: list[SilverRecord],
    quarantine: list[QuarantineRecord],
) -> int:
    if not path.exists():
        return 0
    ingested = 0
    for idx, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
        if not line.strip():
            continue
        ingested += 1
        try:
            row = json.loads(line)
            if not isinstance(row, dict) or not row.get("id"):
                raise ValueError("missing required `id`")
            summary = (
                f"[{row.get('root_cause_class', '')}] ({row.get('fix_type', '')}) "
                f"module={row.get('module', '')} "
                f"enforced_by={row.get('enforced_by', '')} :: {row.get('summary', '')}"
            )
            silver.append(
                _make_record(
                    f"ledger:{row['id']}",
                    "feedback_ledger",
                    str(row.get("session", "")),
                    EPOCH0,
                    "harness",
                    "ledger",
                    f"{row['id']}: {row.get('root_cause_class', '')}",
                    summary,
                    error_count=1,
                    rework_count=1 if "refactor" in str(row.get("fix_type", "")) else 0,
                    base_pain=10,
                )
            )
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    f"ledger:line:{idx}",
                    "feedback_ledger",
                    EPOCH0,
                    f"invalid ledger JSONL: {exc}",
                    line,
                )
            )
    return ingested


def _ingest_governance_docs(
    gov_dir: Path,
    silver: list[SilverRecord],
    quarantine: list[QuarantineRecord],
) -> int:
    if not gov_dir.exists():
        return 0
    ingested = 0
    for path in sorted(gov_dir.glob("GOV-*.md")):
        ingested += 1
        try:
            text = path.read_text(encoding="utf-8")
            if not text.strip():
                raise ValueError("empty governance doc")
            first = next(
                (ln.lstrip("# ").strip() for ln in text.splitlines() if ln.strip()), path.name
            )
            silver.append(
                _make_record(
                    f"gov:{path.name}",
                    "governance_doc",
                    path.stem,
                    EPOCH0,
                    "harness",
                    "governance",
                    first,
                    text,
                    base_pain=4,
                    max_chars=35000,
                )
            )
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    f"gov:{path.name}",
                    "governance_doc",
                    EPOCH0,
                    f"governance read failed: {exc}",
                    path.name,
                )
            )
    return ingested


def _ingest_git_commits(
    repo_dir: Path,
    silver: list[SilverRecord],
    quarantine: list[QuarantineRecord],
) -> int:
    if not (repo_dir / ".git").exists():
        return 0
    proc = subprocess.run(
        [
            "git",
            "-C",
            str(repo_dir),
            "log",
            "--grep=^(fix|revert)",
            "-i",
            "--extended-regexp",
            "--format=%H%x1f%aI%x1f%s%x1f%b%x1e",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        return 0
    ingested = 0
    for chunk in proc.stdout.split("\x1e"):
        chunk = chunk.strip("\n")
        if not chunk.strip():
            continue
        ingested += 1
        parts = chunk.split("\x1f")
        if len(parts) < 3:
            quarantine.append(
                _make_quarantine(
                    f"git:malformed:{ingested}",
                    "git_commit",
                    EPOCH0,
                    "malformed git log record",
                    chunk,
                )
            )
            continue
        sha, iso_ts, subject = parts[0].strip(), parts[1].strip(), parts[2].strip()
        body = parts[3].strip() if len(parts) > 3 else ""
        silver.append(
            _make_record(
                f"git:{sha[:12]}",
                "git_commit",
                sha,
                _normalize_iso_utc(iso_ts),
                "git",
                "commit",
                subject,
                f"{subject}\n{body}".strip(),
                error_count=1,
                rework_count=2 if subject.lower().startswith("revert") else 1,
                base_pain=5,
            )
        )
    return ingested


def compute_table_checksum(parquet_path: Path) -> tuple[int, str]:
    with duckdb.connect() as conn:
        row = conn.execute(
            "SELECT COUNT(*)::BIGINT, COALESCE(SUM(CAST(hash(t) AS DECIMAL(38,0))), 0)::VARCHAR "
            "FROM read_parquet(?) AS t",
            [str(parquet_path)],
        ).fetchone()
        return int(row[0]), str(row[1])


def _write_parquet_models(models: list[BaseModel], schema_sql: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        conn.execute(f"CREATE TABLE t ({schema_sql})")
        if models:
            cols = list(type(models[0]).model_fields.keys())
            rows = [tuple(getattr(m, c) for c in cols) for m in models]
            conn.executemany(f"INSERT INTO t VALUES ({', '.join(['?'] * len(cols))})", rows)
        conn.execute(f"COPY (SELECT * FROM t ORDER BY 1) TO '{dest.as_posix()}' (FORMAT PARQUET)")


_SILVER_SCHEMA = (
    "record_id VARCHAR, source_type VARCHAR, session_id VARCHAR, timestamp_utc VARCHAR, "
    "agent VARCHAR, model VARCHAR, title VARCHAR, content_redacted VARCHAR, "
    "error_count INTEGER, thrash_count INTEGER, deny_count INTEGER, "
    "user_correction_count INTEGER, rework_count INTEGER, pain_score INTEGER, "
    "redaction_count INTEGER"
)
_QUARANTINE_SCHEMA = (
    "raw_id VARCHAR, source_type VARCHAR, timestamp_utc VARCHAR, "
    "error_reason VARCHAR, raw_excerpt_redacted VARCHAR"
)

_GOLD_JSON_LIMIT = 50
_CO_CHANGE_TOP_K = 5
_PI_CONTENT_LIMIT = 400
_GOLD_PROJECTION_VERSION = "gold-projections/1"


def _write_gold_json_projections(silver_path: Path, out_dir: Path, config: BronzeConfig) -> None:
    """Emit compact, bounded, redacted JSON projections beside the Gold Parquet tables."""
    import jsonschema

    schema_path = config.schemas_dir / "gold_projections.schema.json"
    if not schema_path.exists():
        schema_path = DEFAULT_SCHEMAS_DIR / "gold_projections.schema.json"
    validator = jsonschema.Draft202012Validator(json.loads(schema_path.read_text(encoding="utf-8")))
    gold = out_dir / "gold"
    with duckdb.connect() as conn:
        routing = [
            {
                "model": str(r[0]),
                "agent": str(r[1]),
                "pool": str(r[2]),
                "hit_rate_bps": int(r[3]),
                "total_sessions": int(r[4]),
                "success_sessions": int(r[5]),
                "failed_sessions": int(r[6]),
            }
            for r in conn.execute(
                "SELECT model_slug, agent, recommended_pool, hit_rate_bps, total_sessions, "
                "success_sessions, failed_sessions FROM read_parquet(?) "
                "ORDER BY total_sessions DESC, hit_rate_bps DESC, model_slug ASC LIMIT ?",
                [str(gold / "routing_outcomes.parquet"), _GOLD_JSON_LIMIT],
            ).fetchall()
        ]
        health = [
            {
                "module": str(r[0]),
                "token_tax_index": int(r[1]),
                "rework": int(r[2]),
                "churn": int(r[3]),
                "decision": "escalate" if r[1] >= 100 else ("watch" if r[1] >= 40 else "ok"),
            }
            for r in conn.execute(
                "SELECT module_key, token_tax_index, total_rework, total_errors + total_thrash "
                "FROM read_parquet(?) ORDER BY token_tax_index DESC, module_key ASC LIMIT ?",
                [str(gold / "module_health.parquet"), _GOLD_JSON_LIMIT],
            ).fetchall()
        ]
        pairs: dict[str, list[dict[str, Any]]] = {}
        for a, b, count in conn.execute(
            "SELECT file_a, file_b, co_change_count FROM read_parquet(?) "
            "ORDER BY co_change_count DESC, file_a ASC, file_b ASC",
            [str(gold / "co_change_pairs.parquet")],
        ).fetchall():
            for file_name, other in ((str(a), str(b)), (str(b), str(a))):
                bucket = pairs.setdefault(file_name, [])
                if len(bucket) < _CO_CHANGE_TOP_K:
                    bucket.append({"other": other, "co_change_count": int(count)})
        co_change = [
            {"file": name, "top_pairs": pairs[name]} for name in sorted(pairs)[:_GOLD_JSON_LIMIT]
        ]
        pi = [
            {
                "agent": str(r[0]),
                "content_redacted": redact_text(str(r[1])[:_PI_CONTENT_LIMIT])[0][
                    :_PI_CONTENT_LIMIT
                ],
                "timestamp_utc": str(r[2]),
                "pain_score": int(r[3]),
                "user_correction_count": int(r[4]),
                "error_count": int(r[5]),
            }
            for r in conn.execute(
                "SELECT agent, content_redacted, timestamp_utc, pain_score, "
                "user_correction_count, error_count FROM read_parquet(?) "
                "WHERE source_type = 'pi_session' "
                "ORDER BY pain_score DESC, timestamp_utc DESC LIMIT ?",
                [str(silver_path), _GOLD_JSON_LIMIT],
            ).fetchall()
        ]
    payloads = {
        name: {"schema_version": _GOLD_PROJECTION_VERSION, "kind": kind, "rows": rows}
        for name, kind, rows in (
            ("routing_hit_rates.json", "routing_hit_rates", routing),
            ("module_health_top.json", "module_health_top", health),
            ("co_change_top.json", "co_change_top", co_change),
            ("pi_telemetry.json", "pi_telemetry", pi),
        )
    }
    for payload in payloads.values():
        validator.validate(payload)
    for name, payload in payloads.items():
        (gold / name).write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")


def run_medallion(config: BronzeConfig | None = None) -> dict[str, Any]:
    from hkit_data.reporting import (
        build_co_change_pairs,
        build_laya_calibration,
        build_module_health,
        build_routing_outcomes,
    )

    cfg = config or BronzeConfig()
    out_dir = _project_output_dir(cfg.output_dir, cfg.project_name)
    silver: list[SilverRecord] = []
    quarantine: list[QuarantineRecord] = []
    ingested = 0
    ingested += _ingest_feedback_ledger(cfg.feedback_ledger_path, silver, quarantine)
    ingested += _ingest_governance_docs(cfg.governance_dir, silver, quarantine)
    ingested += _ingest_git_commits(cfg.alti_repo_dir, silver, quarantine)
    ingested += _ingest_opencode_db(
        cfg.opencode_db_path,
        silver,
        quarantine,
        project_filter=cfg.project_filter,
        all_projects=cfg.all_projects,
    )
    ingested += _ingest_claude_sessions(
        cfg.claude_projects_dir,
        cfg.claude_glob_pattern,
        silver,
        quarantine,
        project_filter=cfg.project_filter,
        all_projects=cfg.all_projects,
    )
    ingested += _ingest_antigravity_sessions(
        cfg.agy_brain_dir, cfg.project_filter, cfg.all_projects, silver, quarantine
    )
    ingested += _ingest_pi_sessions(
        cfg.pi_sessions_dir, cfg.project_filter, cfg.all_projects, silver, quarantine
    )
    ingested += _ingest_hkit_telemetry(cfg.hkit_storage_dir, silver, quarantine)
    silver_path = out_dir / "silver/records.parquet"
    quarantine_path = silver_path.parent / "quarantine.parquet"
    gold_path = out_dir / "gold/session_signals.parquet"
    _write_parquet_models(silver, _SILVER_SCHEMA, silver_path)
    _write_parquet_models(quarantine, _QUARANTINE_SCHEMA, quarantine_path)
    gold_path.parent.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        conn.execute(
            f"COPY (SELECT * FROM read_parquet('{silver_path.as_posix()}') "
            "WHERE pain_score > 0 OR source_type IN "
            "('feedback_ledger', 'git_commit', 'governance_doc', 'hkit_receipt', "
            "'hkit_hook_state') "
            f"ORDER BY pain_score DESC, record_id ASC) TO '{gold_path.as_posix()}' "
            "(FORMAT PARQUET)"
        )
        session_ct = (
            "SELECT COUNT(*) FROM read_parquet(?) "
            "WHERE source_type IN ('opencode_session', 'claude_session', 'agy_session', "
            "'pi_session')"
        )
        raw_sessions = conn.execute(session_ct, [str(silver_path)]).fetchone()[0]
        signal_sessions = conn.execute(session_ct, [str(gold_path)]).fetchone()[0]
    noise = (
        round(100.0 * (raw_sessions - signal_sessions) / raw_sessions, 2)
        if raw_sessions > 0
        else 0.0
    )
    silver_n, silver_hash = compute_table_checksum(silver_path)
    gold_n, gold_hash = compute_table_checksum(gold_path)
    manifest = {
        "project_name": cfg.project_name,
        "bronze_jail": cfg.bronze_jail,
        "output_dir": str(out_dir),
        "bronze_ingested": ingested,
        "silver_rows": len(silver),
        "quarantine_rows": len(quarantine),
        "conservation_ok": ingested == len(silver) + len(quarantine),
        "silver_checksum": {"count": silver_n, "sum_hash": silver_hash},
        "gold_checksum": {"count": gold_n, "sum_hash": gold_hash},
        "timestamp_utc": datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }
    manifest_path = out_dir / "manifest.json"
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    health = build_module_health(silver_path, out_dir, cfg.alti_repo_dir)
    routing = build_routing_outcomes(silver_path, out_dir)
    copairs = build_co_change_pairs(cfg.alti_repo_dir, out_dir)
    laya = build_laya_calibration(out_dir)
    _write_gold_json_projections(silver_path, out_dir, cfg)
    return {
        **manifest,
        "gold_rows": gold_n,
        "raw_sessions": int(raw_sessions),
        "signal_sessions": int(signal_sessions),
        "noise_discarded_pct": noise,
        "module_health": health,
        "routing_outcomes": routing,
        "co_change_pairs": copairs,
        "laya_calibration": laya,
    }


# Reporting/analytics and Laya symbols live in hkit_data.reporting but are
# re-exported here for backward compatibility.  Resolution is lazy because
# reporting.py imports helpers from this module (breaking the import cycle).
_REPORTING_SYMBOLS = {
    "validate_mining_candidate",
    "export_mining_shards",
    "write_learnings_catalog",
    "score_report",
    "render_epic_markdown",
    "build_laya_calibration",
    "_load_candidates",
    "build_module_health",
    "build_routing_outcomes",
    "build_co_change_pairs",
    "_count_co_change_pairs",
    "_MH_SQL",
    "_ROUTING_SQL",
    "_SHARD_A_SQL",
    "_SHARD_B_SQL",
    "run_cli",
}


def __getattr__(name: str) -> Any:
    if name in _REPORTING_SYMBOLS:
        from hkit_data import reporting

        return getattr(reporting, name)
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")


def main(argv: list[str] | None = None) -> int:
    """CLI entry point; dispatch lives in the reporting module it drives."""
    from hkit_data.reporting import run_cli

    return run_cli(argv)


if __name__ == "__main__":
    sys.exit(main())
