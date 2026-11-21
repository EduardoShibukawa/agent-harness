"""Minimal Medallion ETL (Bronze RO -> Silver -> Gold), citation validator, and reports."""

from __future__ import annotations

import json
import re
import sqlite3
import subprocess
import sys
from dataclasses import dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

import duckdb
from pydantic import BaseModel, ConfigDict, Field

DEFAULT_CORPUS_ROOT = Path("/Users/shibuka/orca/workspaces/alti/grouper")
DEFAULT_OPENCODE_DB = Path.home() / ".local/share/opencode/opencode.db"
DEFAULT_CLAUDE_PROJECTS = Path.home() / ".claude/projects"
DEFAULT_OUTPUT_DIR = Path("/Users/shibuka/orca/agent-harness/.storage/medallion")
DEFAULT_SCHEMAS_DIR = Path("/Users/shibuka/orca/agent-harness/schemas")
EPOCH0 = "1970-01-01T00:00:00Z"
_SECRETS = [
    (re.compile(r"sk-[A-Za-z0-9_\-]{10,}"), "[REDACTED_API_KEY]"),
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
_DENY = re.compile(
    r"(?i)(blocked:|permission denied|exit code 2|exit 2|hook error|atr-d01|"
    r"bypasses|forbidden|denied|eacces)"
)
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
    claude_glob_pattern: str = "*alti*"
    output_dir: Path = DEFAULT_OUTPUT_DIR
    schemas_dir: Path = DEFAULT_SCHEMAS_DIR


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
    return any(p.search(text) for p, _ in _SECRETS[:4])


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
    ct, r1 = redact_text(title[:300])
    cr, r2 = redact_text(content[:max_chars])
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
        redaction_count=r1 + r2,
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


def _ingest_opencode_db(
    db_path: Path,
    silver: list[SilverRecord],
    quarantine: list[QuarantineRecord],
) -> int:
    if not db_path.exists():
        return 0
    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    conn.row_factory = sqlite3.Row
    try:
        sessions = conn.execute(
            "SELECT id, directory, title, agent, model, time_created, idle_outcome, "
            "resume_attempts FROM session_v2 WHERE directory LIKE '%alti%' ORDER BY id"
        ).fetchall()
        msg_rows = conn.execute(
            "SELECT m.session_id, m.type, m.seq, m.data FROM session_message m "
            "JOIN session_v2 s ON s.id = m.session_id WHERE s.directory LIKE '%alti%' "
            "ORDER BY m.session_id, m.seq"
        ).fetchall()
    finally:
        conn.close()
    by_session: dict[str, list[tuple[str, int, str]]] = {}
    for row in msg_rows:
        by_session.setdefault(row["session_id"], []).append((row["type"], row["seq"], row["data"]))
    ingested = 0
    for s in sessions:
        ingested += 1
        sid = s["id"]
        counts = dict(
            errors=1 if s["idle_outcome"] == "failed" else 0,
            thrash=int(s["resume_attempts"] or 0) + (s["idle_outcome"] == "interrupted"),
            deny=0,
            corr=0,
            rework=0,
        )
        excerpts: list[str] = []
        seen_err: dict[str, int] = {}
        edited: dict[str, int] = {}
        user_turns = 0
        try:
            for mtype, _seq, raw_data in by_session.get(sid, []):
                payload = json.loads(raw_data)
                if not isinstance(payload, dict):
                    raise ValueError("message payload is not JSON object")
                if mtype == "compaction":
                    counts["thrash"] += 1
                if payload.get("finish") == "error" or payload.get("error"):
                    counts["errors"] += 1
                    err = payload.get("error") or "assistant_error"
                    excerpts.append(f"[ERR] {json.dumps(err)[:280]}")
                if mtype == "user":
                    utext = str(payload.get("text") or "").strip()
                    if user_turns > 0 and utext and _CORRECTION.search(utext):
                        counts["corr"] += 1
                        excerpts.append(f"[USER_CORR] {utext[:320]}")
                    elif user_turns == 0 and utext:
                        excerpts.append(f"[PROMPT] {utext[:220]}")
                    user_turns += 1
                for item in payload.get("content") or []:
                    if not isinstance(item, dict):
                        continue
                    ctype = item.get("type")
                    if ctype == "tool":
                        tname = str(item.get("name") or "")
                        st = item.get("state") or {}
                        inp = st.get("input") if isinstance(st, dict) else {}
                        if isinstance(inp, dict):
                            fpath = inp.get("filePath") or inp.get("path")
                            if isinstance(fpath, str) and tname in ("edit", "write"):
                                edited[fpath] = edited.get(fpath, 0) + 1
                                if edited[fpath] >= 3:
                                    counts["rework"] += 1
                        status = st.get("status") if isinstance(st, dict) else None
                        err_obj = st.get("error") if isinstance(st, dict) else None
                        meta = st.get("metadata") if isinstance(st, dict) else {}
                        exit_code = meta.get("exit") if isinstance(meta, dict) else None
                        out_txt = str(st.get("output") or "") if isinstance(st, dict) else ""
                        bad_exit = isinstance(exit_code, int) and exit_code
                        if status == "error" or err_obj or bad_exit:
                            counts["errors"] += 1
                            msg = json.dumps(err_obj) if err_obj else out_txt[:280]
                            sig = msg[:80]
                            seen_err[sig] = seen_err.get(sig, 0) + 1
                            if seen_err[sig] >= 2:
                                counts["thrash"] += 1
                            if _DENY.search(msg):
                                counts["deny"] += 1
                            excerpts.append(f"[TOOL:{tname}] {msg[:320]}")
                    elif ctype == "text":
                        txt = str(item.get("text") or "")
                        if _DENY.search(txt):
                            counts["deny"] += 1
                            excerpts.append(f"[TEXT_DENY] {txt[:280]}")
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    f"opencode:{sid}",
                    "opencode_session",
                    _epoch_ms_to_utc(s["time_created"]),
                    f"corrupt opencode message: {exc}",
                    str(s["title"] or sid),
                )
            )
            continue
        body = (
            f"dir={s['directory']} outcome={s['idle_outcome']} title={s['title'] or ''}\n"
            + "\n".join(excerpts)
        )
        silver.append(
            _make_record(
                f"opencode:{sid}",
                "opencode_session",
                sid,
                _epoch_ms_to_utc(s["time_created"]),
                str(s["agent"] or "opencode"),
                str(s["model"] or "unknown"),
                str(s["title"] or sid),
                body,
                error_count=counts["errors"],
                thrash_count=counts["thrash"],
                deny_count=counts["deny"],
                user_correction_count=counts["corr"],
                rework_count=counts["rework"],
            )
        )
    return ingested


def _ingest_claude_sessions(
    claude_dir: Path,
    glob_pattern: str,
    silver: list[SilverRecord],
    quarantine: list[QuarantineRecord],
) -> int:
    if not claude_dir.exists():
        return 0
    files = [
        p
        for proj in sorted(claude_dir.glob(glob_pattern))
        if proj.is_dir()
        for p in sorted(proj.glob("*.jsonl"))
    ]
    ingested = 0
    for fpath in files:
        ingested += 1
        sid = fpath.stem
        counts = dict(errors=0, thrash=0, deny=0, corr=0, rework=0)
        excerpts: list[str] = []
        first_ts: str | None = None
        title = sid
        user_turns = 0
        seen: dict[str, int] = {}
        try:
            lines = fpath.read_text(encoding="utf-8").splitlines()
            if not lines:
                raise ValueError("empty jsonl file")
            for raw_line in lines:
                if not raw_line.strip():
                    continue
                entry = json.loads(raw_line)
                if not isinstance(entry, dict):
                    raise ValueError("non-object JSONL row")
                if first_ts is None and entry.get("timestamp"):
                    first_ts = _normalize_iso_utc(str(entry["timestamp"]))
                etype, msg = entry.get("type"), entry.get("message")
                if not isinstance(msg, dict):
                    continue
                content = msg.get("content")
                if etype == "user":
                    if isinstance(content, str):
                        if user_turns == 0:
                            title = content.splitlines()[0][:120]
                            excerpts.append(f"[PROMPT] {content[:220]}")
                        elif _CORRECTION.search(content):
                            counts["corr"] += 1
                            excerpts.append(f"[USER_CORR] {content[:320]}")
                        user_turns += 1
                    elif isinstance(content, list):
                        for item in content:
                            if not isinstance(item, dict):
                                continue
                            if item.get("type") == "text":
                                txt = str(item.get("text") or "")
                                if user_turns == 0 and title == sid and txt.strip():
                                    title = txt.splitlines()[0][:120]
                                    excerpts.append(f"[PROMPT] {txt[:220]}")
                                elif user_turns > 0 and _CORRECTION.search(txt):
                                    counts["corr"] += 1
                                    excerpts.append(f"[USER_CORR] {txt[:320]}")
                            elif item.get("type") == "tool_result" and item.get("is_error"):
                                counts["errors"] += 1
                                cerr = str(item.get("content") or "")
                                sig = cerr[:80]
                                seen[sig] = seen.get(sig, 0) + 1
                                if seen[sig] >= 2:
                                    counts["thrash"] += 1
                                if _DENY.search(cerr):
                                    counts["deny"] += 1
                                excerpts.append(f"[TOOL_ERR] {cerr[:320]}")
                        user_turns += 1
                elif etype == "assistant" and isinstance(content, list):
                    for item in content:
                        if isinstance(item, dict) and item.get("type") == "text":
                            txt = str(item.get("text") or "")
                            if _ERROR.search(txt) and "hook error" in txt.lower():
                                counts["rework"] += 1
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    f"claude:{sid}",
                    "claude_session",
                    first_ts or EPOCH0,
                    f"invalid claude jsonl: {exc}",
                    fpath.name,
                )
            )
            continue
        if title.startswith("Name this chat from the user's first request"):
            counts = dict.fromkeys(counts, 0)
        silver.append(
            _make_record(
                f"claude:{sid}",
                "claude_session",
                sid,
                first_ts or EPOCH0,
                "claude",
                "claude",
                title,
                f"file={fpath.parent.name}/{fpath.name}\n" + "\n".join(excerpts),
                error_count=counts["errors"],
                thrash_count=counts["thrash"],
                deny_count=counts["deny"],
                user_correction_count=counts["corr"],
                rework_count=counts["rework"],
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


def run_medallion(config: BronzeConfig | None = None) -> dict[str, Any]:
    from hkit_data.reporting import (
        build_co_change_pairs,
        build_laya_calibration,
        build_module_health,
        build_routing_outcomes,
    )

    cfg = config or BronzeConfig()
    silver: list[SilverRecord] = []
    quarantine: list[QuarantineRecord] = []
    ingested = 0
    for fn, args in (
        (_ingest_feedback_ledger, (cfg.feedback_ledger_path,)),
        (_ingest_governance_docs, (cfg.governance_dir,)),
        (_ingest_git_commits, (cfg.alti_repo_dir,)),
        (_ingest_opencode_db, (cfg.opencode_db_path,)),
        (_ingest_claude_sessions, (cfg.claude_projects_dir, cfg.claude_glob_pattern)),
    ):
        ingested += fn(*args, silver, quarantine)
    silver_path = cfg.output_dir / "silver/records.parquet"
    quarantine_path = silver_path.parent / "quarantine.parquet"
    gold_path = cfg.output_dir / "gold/session_signals.parquet"
    _write_parquet_models(silver, _SILVER_SCHEMA, silver_path)
    _write_parquet_models(quarantine, _QUARANTINE_SCHEMA, quarantine_path)
    gold_path.parent.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        conn.execute(
            f"COPY (SELECT * FROM read_parquet('{silver_path.as_posix()}') "
            "WHERE pain_score > 0 OR source_type IN "
            "('feedback_ledger', 'git_commit', 'governance_doc') "
            f"ORDER BY pain_score DESC, record_id ASC) TO '{gold_path.as_posix()}' "
            "(FORMAT PARQUET)"
        )
        session_ct = (
            "SELECT COUNT(*) FROM read_parquet(?) "
            "WHERE source_type IN ('opencode_session', 'claude_session')"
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
        "bronze_ingested": ingested,
        "silver_rows": len(silver),
        "quarantine_rows": len(quarantine),
        "conservation_ok": ingested == len(silver) + len(quarantine),
        "silver_checksum": {"count": silver_n, "sum_hash": silver_hash},
        "gold_checksum": {"count": gold_n, "sum_hash": gold_hash},
        "timestamp_utc": datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }
    manifest_path = cfg.output_dir / "manifest.json"
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    health = build_module_health(silver_path, cfg.output_dir)
    routing = build_routing_outcomes(silver_path, cfg.output_dir)
    copairs = build_co_change_pairs(cfg.alti_repo_dir, cfg.output_dir)
    laya = build_laya_calibration(cfg.output_dir)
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
