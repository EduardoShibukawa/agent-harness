"""Minimal Medallion ETL (Bronze RO -> Silver -> Gold), citation validator, and reports."""

from __future__ import annotations

import argparse
import itertools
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
import jsonschema
from pydantic import BaseModel, ConfigDict, Field

DEFAULT_CORPUS_ROOT = Path("/Users/shibuka/orca/workspaces/alti/grouper")
DEFAULT_OPENCODE_DB = Path.home() / ".local/share/opencode/opencode.db"
DEFAULT_CLAUDE_PROJECTS = Path.home() / ".claude/projects"
DEFAULT_OUTPUT_DIR = Path("/Users/shibuka/orca/agent-harness/.storage/medallion")
DEFAULT_SCHEMAS_DIR = Path("/Users/shibuka/orca/agent-harness/schemas")

_SECRET_PATTERNS: list[tuple[re.Pattern[str], str]] = [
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

_CORRECTION_RE = re.compile(
    r"(?i)\b(wrong|instead|revert|stop|errado|não|nao|corrija|faltou|esquec|por que|why did you|"
    r"do not|don't|never|proibido)\b"
)
_DENY_RE = re.compile(
    r"(?i)(blocked:|permission denied|exit code 2|exit 2|hook error|atr-d01|bypasses|"
    r"forbidden|denied|eacces)"
)
_ERROR_RE = re.compile(
    r"(?i)(traceback|assertionerror|syntaxerror|typeerror|sqlite3\.operationalerror|"
    r"non 2xx|failed|error:|exception)"
)


@dataclass(frozen=True)
class BronzeConfig:
    """Strictly read-only Bronze locations plus derived Silver/Gold output root."""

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
    """Redact API keys, bearer tokens, secret/cookie KV pairs, emails, and huge blobs."""
    if not text:
        return "", 0
    total = 0
    out = text
    for pattern, repl in _SECRET_PATTERNS:
        out, count = pattern.subn(repl, out)
        total += count
    return out, total


def _contains_unredacted_secret(text: str) -> bool:
    return any(pattern.search(text) for pattern, _ in _SECRET_PATTERNS[:4])


def _epoch_ms_to_utc(ms: Any) -> str:
    if isinstance(ms, (int, float)) and ms > 0:
        sec = ms / 1000.0 if ms > 1e11 else float(ms)
        return datetime.fromtimestamp(sec, tz=UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
    return "1970-01-01T00:00:00Z"


def _normalize_iso_utc(raw: str | None) -> str:
    if not raw:
        return "1970-01-01T00:00:00Z"
    try:
        dt = datetime.fromisoformat(raw.replace("Z", "+00:00"))
        return dt.astimezone(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
    except ValueError:
        return "1970-01-01T00:00:00Z"


def _collapse_ws(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


def _make_record(
    *,
    record_id: str,
    source_type: str,
    session_id: str,
    timestamp_utc: str,
    agent: str,
    model: str,
    title: str,
    content: str,
    error_count: int = 0,
    thrash_count: int = 0,
    deny_count: int = 0,
    user_correction_count: int = 0,
    rework_count: int = 0,
    base_pain: int = 0,
    max_chars: int = 24000,
) -> SilverRecord:
    clipped_title, r1 = redact_text(title[:300])
    clipped_content = content[:max_chars]
    redacted_content, r2 = redact_text(clipped_content)
    pain = (
        base_pain
        + error_count * 2
        + thrash_count * 3
        + deny_count * 4
        + user_correction_count * 4
        + rework_count * 2
    )
    return SilverRecord(
        record_id=record_id,
        source_type=source_type,
        session_id=session_id,
        timestamp_utc=timestamp_utc,
        agent=agent,
        model=model,
        title=clipped_title,
        content_redacted=redacted_content,
        error_count=error_count,
        thrash_count=thrash_count,
        deny_count=deny_count,
        user_correction_count=user_correction_count,
        rework_count=rework_count,
        pain_score=pain,
        redaction_count=r1 + r2,
    )


def _make_quarantine(
    *,
    raw_id: str,
    source_type: str,
    timestamp_utc: str,
    error_reason: str,
    raw_excerpt: str,
) -> QuarantineRecord:
    reason_r, _ = redact_text(error_reason[:500])
    excerpt_r, _ = redact_text(raw_excerpt[:1000])
    return QuarantineRecord(
        raw_id=raw_id,
        source_type=source_type,
        timestamp_utc=timestamp_utc,
        error_reason=reason_r,
        raw_excerpt_redacted=excerpt_r,
    )


def _ingest_feedback_ledger(
    path: Path, silver: list[SilverRecord], quarantine: list[QuarantineRecord]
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
            rid = f"ledger:{row['id']}"
            summary = (
                f"[{row.get('root_cause_class', '')}] ({row.get('fix_type', '')}) "
                f"module={row.get('module', '')} enforced_by={row.get('enforced_by', '')} :: "
                f"{row.get('summary', '')}"
            )
            silver.append(
                _make_record(
                    record_id=rid,
                    source_type="feedback_ledger",
                    session_id=str(row.get("session", "")),
                    timestamp_utc="1970-01-01T00:00:00Z",
                    agent="harness",
                    model="ledger",
                    title=f"{row['id']}: {row.get('root_cause_class', '')}",
                    content=summary,
                    error_count=1,
                    rework_count=1 if "refactor" in str(row.get("fix_type", "")) else 0,
                    base_pain=10,
                )
            )
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    raw_id=f"ledger:line:{idx}",
                    source_type="feedback_ledger",
                    timestamp_utc="1970-01-01T00:00:00Z",
                    error_reason=f"invalid ledger JSONL: {exc}",
                    raw_excerpt=line,
                )
            )
    return ingested


def _ingest_governance_docs(
    gov_dir: Path, silver: list[SilverRecord], quarantine: list[QuarantineRecord]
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
            first_line = next(
                (ln.lstrip("# ").strip() for ln in text.splitlines() if ln.strip()), path.name
            )
            silver.append(
                _make_record(
                    record_id=f"gov:{path.name}",
                    source_type="governance_doc",
                    session_id=path.stem,
                    timestamp_utc="1970-01-01T00:00:00Z",
                    agent="harness",
                    model="governance",
                    title=first_line,
                    content=text,
                    base_pain=4,
                    max_chars=35000,
                )
            )
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    raw_id=f"gov:{path.name}",
                    source_type="governance_doc",
                    timestamp_utc="1970-01-01T00:00:00Z",
                    error_reason=f"governance read failed: {exc}",
                    raw_excerpt=path.name,
                )
            )
    return ingested


def _ingest_git_commits(
    repo_dir: Path, silver: list[SilverRecord], quarantine: list[QuarantineRecord]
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
                    raw_id=f"git:malformed:{ingested}",
                    source_type="git_commit",
                    timestamp_utc="1970-01-01T00:00:00Z",
                    error_reason="malformed git log record",
                    raw_excerpt=chunk,
                )
            )
            continue
        sha, iso_ts, subject = parts[0].strip(), parts[1].strip(), parts[2].strip()
        body = parts[3].strip() if len(parts) > 3 else ""
        is_revert = subject.lower().startswith("revert")
        silver.append(
            _make_record(
                record_id=f"git:{sha[:12]}",
                source_type="git_commit",
                session_id=sha,
                timestamp_utc=_normalize_iso_utc(iso_ts),
                agent="git",
                model="commit",
                title=subject,
                content=f"{subject}\n{body}".strip(),
                error_count=1,
                rework_count=2 if is_revert else 1,
                base_pain=5,
            )
        )
    return ingested


def _ingest_opencode_db(
    db_path: Path, silver: list[SilverRecord], quarantine: list[QuarantineRecord]
) -> int:
    if not db_path.exists():
        return 0
    uri = f"file:{db_path}?mode=ro"
    conn = sqlite3.connect(uri, uri=True)
    conn.row_factory = sqlite3.Row
    try:
        sessions = conn.execute(
            """
            SELECT id, directory, title, agent, model, time_created, idle_outcome, resume_attempts
            FROM session_v2
            WHERE directory LIKE '%alti%'
            ORDER BY id
            """
        ).fetchall()
        msg_rows = conn.execute(
            """
            SELECT m.session_id, m.type, m.seq, m.data
            FROM session_message m
            JOIN session_v2 s ON s.id = m.session_id
            WHERE s.directory LIKE '%alti%'
            ORDER BY m.session_id, m.seq
            """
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
        msgs = by_session.get(sid, [])
        error_count = 1 if s["idle_outcome"] == "failed" else 0
        thrash_count = int(s["resume_attempts"] or 0) + (
            1 if s["idle_outcome"] == "interrupted" else 0
        )
        deny_count = 0
        user_corr = 0
        rework = 0
        excerpts: list[str] = []
        seen_err_sigs: dict[str, int] = {}
        edited_paths: dict[str, int] = {}
        user_turns = 0

        try:
            for mtype, _seq, raw_data in msgs:
                payload = json.loads(raw_data)
                if not isinstance(payload, dict):
                    raise ValueError("message payload is not JSON object")
                if mtype == "compaction":
                    thrash_count += 1
                if payload.get("finish") == "error" or payload.get("error"):
                    error_count += 1
                    err_txt = json.dumps(payload.get("error") or "assistant_error")[:280]
                    excerpts.append(f"[ERR] {err_txt}")
                if mtype == "user":
                    utext = str(payload.get("text") or "").strip()
                    if user_turns > 0 and utext and _CORRECTION_RE.search(utext):
                        user_corr += 1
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
                                edited_paths[fpath] = edited_paths.get(fpath, 0) + 1
                                if edited_paths[fpath] >= 3:
                                    rework += 1
                        status = st.get("status") if isinstance(st, dict) else None
                        err_obj = st.get("error") if isinstance(st, dict) else None
                        meta = st.get("metadata") if isinstance(st, dict) else {}
                        exit_code = meta.get("exit") if isinstance(meta, dict) else None
                        out_txt = str(st.get("output") or "") if isinstance(st, dict) else ""
                        if (
                            status == "error"
                            or err_obj
                            or (isinstance(exit_code, int) and exit_code != 0)
                        ):
                            error_count += 1
                            msg_snippet = json.dumps(err_obj) if err_obj else out_txt[:280]
                            sig = msg_snippet[:80]
                            seen_err_sigs[sig] = seen_err_sigs.get(sig, 0) + 1
                            if seen_err_sigs[sig] >= 2:
                                thrash_count += 1
                            if _DENY_RE.search(msg_snippet):
                                deny_count += 1
                            excerpts.append(f"[TOOL:{tname}] {msg_snippet[:320]}")
                    elif ctype == "text":
                        txt = str(item.get("text") or "")
                        if _DENY_RE.search(txt):
                            deny_count += 1
                            excerpts.append(f"[TEXT_DENY] {txt[:280]}")
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    raw_id=f"opencode:{sid}",
                    source_type="opencode_session",
                    timestamp_utc=_epoch_ms_to_utc(s["time_created"]),
                    error_reason=f"corrupt opencode message: {exc}",
                    raw_excerpt=str(s["title"] or sid),
                )
            )
            continue

        body = (
            f"dir={s['directory']} outcome={s['idle_outcome']} title={s['title'] or ''}\n"
            + "\n".join(excerpts)
        )
        silver.append(
            _make_record(
                record_id=f"opencode:{sid}",
                source_type="opencode_session",
                session_id=sid,
                timestamp_utc=_epoch_ms_to_utc(s["time_created"]),
                agent=str(s["agent"] or "opencode"),
                model=str(s["model"] or "unknown"),
                title=str(s["title"] or sid),
                content=body,
                error_count=error_count,
                thrash_count=thrash_count,
                deny_count=deny_count,
                user_correction_count=user_corr,
                rework_count=rework,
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
    files: list[Path] = []
    for proj in sorted(claude_dir.glob(glob_pattern)):
        if proj.is_dir():
            files.extend(sorted(proj.glob("*.jsonl")))
    ingested = 0
    for fpath in files:
        ingested += 1
        sid = fpath.stem
        error_count = 0
        thrash_count = 0
        deny_count = 0
        user_corr = 0
        rework = 0
        excerpts: list[str] = []
        first_ts: str | None = None
        title = sid
        user_turns = 0
        seen_sigs: dict[str, int] = {}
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
                etype = entry.get("type")
                msg = entry.get("message")
                if not isinstance(msg, dict):
                    continue
                content = msg.get("content")
                if etype == "user":
                    if isinstance(content, str):
                        if user_turns == 0:
                            title = content.splitlines()[0][:120]
                            excerpts.append(f"[PROMPT] {content[:220]}")
                        elif _CORRECTION_RE.search(content):
                            user_corr += 1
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
                                elif user_turns > 0 and _CORRECTION_RE.search(txt):
                                    user_corr += 1
                                    excerpts.append(f"[USER_CORR] {txt[:320]}")
                            elif item.get("type") == "tool_result" and item.get("is_error"):
                                error_count += 1
                                cerr = str(item.get("content") or "")
                                sig = cerr[:80]
                                seen_sigs[sig] = seen_sigs.get(sig, 0) + 1
                                if seen_sigs[sig] >= 2:
                                    thrash_count += 1
                                if _DENY_RE.search(cerr):
                                    deny_count += 1
                                excerpts.append(f"[TOOL_ERR] {cerr[:320]}")
                        user_turns += 1
                elif etype == "assistant" and isinstance(content, list):
                    for item in content:
                        if isinstance(item, dict) and item.get("type") == "text":
                            txt = str(item.get("text") or "")
                            if _ERROR_RE.search(txt) and "hook error" in txt.lower():
                                rework += 1
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    raw_id=f"claude:{sid}",
                    source_type="claude_session",
                    timestamp_utc=first_ts or "1970-01-01T00:00:00Z",
                    error_reason=f"invalid claude jsonl: {exc}",
                    raw_excerpt=str(fpath.name),
                )
            )
            continue

        is_auto_title = title.startswith("Name this chat from the user's first request")
        if is_auto_title:
            error_count = thrash_count = deny_count = user_corr = rework = 0
        silver.append(
            _make_record(
                record_id=f"claude:{sid}",
                source_type="claude_session",
                session_id=sid,
                timestamp_utc=first_ts or "1970-01-01T00:00:00Z",
                agent="claude",
                model="claude",
                title=title,
                content=f"file={fpath.parent.name}/{fpath.name}\n" + "\n".join(excerpts),
                error_count=error_count,
                thrash_count=thrash_count,
                deny_count=deny_count,
                user_correction_count=user_corr,
                rework_count=rework,
            )
        )
    return ingested


def compute_table_checksum(parquet_path: Path) -> tuple[int, str]:
    """Order-independent checksum via SUM(CAST(hash(t) AS DECIMAL(38,0))); never BIT_XOR."""
    conn = duckdb.connect()
    try:
        row = conn.execute(
            "SELECT COUNT(*)::BIGINT, "
            "COALESCE(SUM(CAST(hash(t) AS DECIMAL(38,0))), 0)::VARCHAR "
            "FROM read_parquet(?) AS t",
            [str(parquet_path)],
        ).fetchone()
        return int(row[0]), str(row[1])
    finally:
        conn.close()


def _write_parquet_models(models: list[BaseModel], schema_sql: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    conn = duckdb.connect()
    try:
        conn.execute(f"CREATE TABLE t ({schema_sql})")
        if models:
            cols = list(type(models[0]).model_fields.keys())
            placeholders = ", ".join(["?"] * len(cols))
            rows = [tuple(getattr(m, c) for c in cols) for m in models]
            conn.executemany(f"INSERT INTO t VALUES ({placeholders})", rows)
        conn.execute(f"COPY (SELECT * FROM t ORDER BY 1) TO '{dest.as_posix()}' (FORMAT PARQUET)")
    finally:
        conn.close()


def run_medallion(config: BronzeConfig | None = None) -> dict[str, Any]:
    """Execute read-only Bronze -> redacted Silver/Quarantine -> Gold session_signals."""
    cfg = config or BronzeConfig()
    silver: list[SilverRecord] = []
    quarantine: list[QuarantineRecord] = []

    ingested = 0
    ingested += _ingest_feedback_ledger(cfg.feedback_ledger_path, silver, quarantine)
    ingested += _ingest_governance_docs(cfg.governance_dir, silver, quarantine)
    ingested += _ingest_git_commits(cfg.alti_repo_dir, silver, quarantine)
    ingested += _ingest_opencode_db(cfg.opencode_db_path, silver, quarantine)
    ingested += _ingest_claude_sessions(
        cfg.claude_projects_dir, cfg.claude_glob_pattern, silver, quarantine
    )

    silver_path = cfg.output_dir / "silver/records.parquet"
    quarantine_path = cfg.output_dir / "silver/quarantine.parquet"
    gold_path = cfg.output_dir / "gold/session_signals.parquet"

    _write_parquet_models(
        silver,
        "record_id VARCHAR, source_type VARCHAR, session_id VARCHAR, timestamp_utc VARCHAR, "
        "agent VARCHAR, model VARCHAR, title VARCHAR, content_redacted VARCHAR, "
        "error_count INTEGER, thrash_count INTEGER, deny_count INTEGER, "
        "user_correction_count INTEGER, rework_count INTEGER, pain_score INTEGER, "
        "redaction_count INTEGER",
        silver_path,
    )
    _write_parquet_models(
        quarantine,
        "raw_id VARCHAR, source_type VARCHAR, timestamp_utc VARCHAR, "
        "error_reason VARCHAR, raw_excerpt_redacted VARCHAR",
        quarantine_path,
    )

    gold_path.parent.mkdir(parents=True, exist_ok=True)
    conn = duckdb.connect()
    try:
        conn.execute(
            f"""
            COPY (
                SELECT *
                FROM read_parquet('{silver_path.as_posix()}')
                WHERE pain_score > 0
                   OR source_type IN ('feedback_ledger', 'git_commit', 'governance_doc')
                ORDER BY pain_score DESC, record_id ASC
            ) TO '{gold_path.as_posix()}' (FORMAT PARQUET)
            """
        )
        raw_sessions = conn.execute(
            "SELECT COUNT(*) FROM read_parquet(?) "
            "WHERE source_type IN ('opencode_session', 'claude_session')",
            [str(silver_path)],
        ).fetchone()[0]
        signal_sessions = conn.execute(
            "SELECT COUNT(*) FROM read_parquet(?) "
            "WHERE source_type IN ('opencode_session', 'claude_session')",
            [str(gold_path)],
        ).fetchone()[0]
    finally:
        conn.close()

    noise_discarded_pct = (
        round(100.0 * (raw_sessions - signal_sessions) / raw_sessions, 2)
        if raw_sessions > 0
        else 0.0
    )
    silver_n, silver_hash = compute_table_checksum(silver_path)
    gold_n, gold_hash = compute_table_checksum(gold_path)
    health_stats = build_module_health(silver_path, cfg.output_dir)
    routing_stats = build_routing_outcomes(silver_path, cfg.output_dir)
    co_change_stats = build_co_change_pairs(cfg.alti_repo_dir, cfg.output_dir)

    return {
        "bronze_ingested": ingested,
        "silver_rows": len(silver),
        "quarantine_rows": len(quarantine),
        "conservation_ok": ingested == len(silver) + len(quarantine),
        "gold_rows": gold_n,
        "raw_sessions": int(raw_sessions),
        "signal_sessions": int(signal_sessions),
        "noise_discarded_pct": noise_discarded_pct,
        "silver_checksum": {"count": silver_n, "sum_hash": silver_hash},
        "gold_checksum": {"count": gold_n, "sum_hash": gold_hash},
        "module_health": health_stats,
        "routing_outcomes": routing_stats,
        "co_change_pairs": co_change_stats,
    }


def build_module_health(
    silver_parquet: Path, output_dir: Path = DEFAULT_OUTPUT_DIR
) -> dict[str, Any]:
    """Aggregate Silver pain/rework signals into Gold module_health.parquet (Token Tax)."""
    dest = output_dir / "gold/module_health.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    conn = duckdb.connect()
    try:
        conn.execute(
            f"""
            COPY (
                WITH tagged AS (
                    SELECT
                        source_type,
                        CASE
                            WHEN source_type = 'feedback_ledger'
                                 AND regexp_extract(content_redacted, 'module=([^ ]+)', 1) <> ''
                                THEN regexp_extract(content_redacted, 'module=([^ ]+)', 1)
                            WHEN source_type = 'opencode_session'
                                 AND regexp_extract(content_redacted, 'dir=([^ \\n]+)', 1) <> ''
                                THEN regexp_extract(content_redacted, 'dir=([^ \\n]+)', 1)
                            WHEN source_type = 'governance_doc'
                                THEN split_part(record_id, ':', 2)
                            ELSE source_type || ':' || coalesce(nullif(agent, ''), 'unknown')
                        END AS module_key,
                        pain_score,
                        error_count,
                        thrash_count,
                        deny_count,
                        user_correction_count,
                        rework_count
                    FROM read_parquet('{silver_parquet.as_posix()}')
                )
                SELECT
                    module_key,
                    source_type,
                    COUNT(*)::BIGINT AS record_count,
                    SUM(pain_score)::BIGINT AS total_pain_score,
                    ROUND(AVG(pain_score), 2)::DOUBLE AS avg_pain_score,
                    SUM(error_count)::BIGINT AS total_errors,
                    SUM(thrash_count)::BIGINT AS total_thrash,
                    SUM(deny_count)::BIGINT AS total_denies,
                    SUM(user_correction_count)::BIGINT AS total_user_corrections,
                    SUM(rework_count)::BIGINT AS total_rework,
                    ROUND(
                        (SUM(error_count) + SUM(thrash_count) + SUM(rework_count))::DOUBLE
                        / GREATEST(COUNT(*), 1),
                        3
                    )::DOUBLE AS defect_density,
                    (
                        SUM(pain_score)
                        + SUM(thrash_count) * 3
                        + SUM(rework_count) * 4
                        + SUM(deny_count) * 2
                    )::BIGINT AS token_tax_index
                FROM tagged
                GROUP BY module_key, source_type
                ORDER BY token_tax_index DESC, module_key ASC, source_type ASC
            ) TO '{dest.as_posix()}' (FORMAT PARQUET)
            """
        )
    finally:
        conn.close()
    count, sum_hash = compute_table_checksum(dest)
    return {"path": str(dest), "rows": count, "sum_hash": sum_hash}


def build_routing_outcomes(
    silver_parquet: Path, output_dir: Path = DEFAULT_OUTPUT_DIR
) -> dict[str, Any]:
    """Aggregate Silver sessions into Gold routing_outcomes (model/agent hit rates)."""
    dest = output_dir / "gold/routing_outcomes.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    conn = duckdb.connect()
    try:
        conn.execute(
            f"""
            COPY (
                WITH sessions AS (
                    SELECT
                        CASE
                            WHEN starts_with(model, '{{') AND json_valid(model)
                                THEN coalesce(
                                    nullif(json_extract_string(model, '$.providerID'), ''),
                                    'unknown'
                                )
                                    || '/'
                                    || CASE
                                        WHEN contains(
                                            coalesce(json_extract_string(model, '$.id'), ''), '/'
                                        )
                                            THEN json_extract_string(model, '$.id')
                                        ELSE coalesce(
                                            nullif(json_extract_string(model, '$.id'), ''),
                                            'unknown'
                                        )
                                    END
                            ELSE model
                        END AS model_slug,
                        agent,
                        content_redacted,
                        deny_count,
                        pain_score,
                        thrash_count
                    FROM read_parquet('{silver_parquet.as_posix()}')
                    WHERE source_type IN ('opencode_session', 'claude_session')
                ),
                agg AS (
                    SELECT
                        model_slug,
                        agent,
                        COUNT(*)::BIGINT AS total_sessions,
                        SUM(
                            CASE WHEN NOT (
                                content_redacted ILIKE '%outcome=failed%' OR deny_count > 0
                            ) THEN 1 ELSE 0 END
                        )::BIGINT AS success_sessions,
                        SUM(
                            CASE WHEN (
                                content_redacted ILIKE '%outcome=failed%' OR deny_count > 0
                            ) THEN 1 ELSE 0 END
                        )::BIGINT AS failed_sessions,
                        SUM(
                            CASE WHEN (
                                content_redacted ILIKE '%404%'
                                OR content_redacted ILIKE '%not found%'
                                OR content_redacted ILIKE '%non 2xx%'
                            ) THEN 1 ELSE 0 END
                        )::BIGINT AS http_404_count,
                        ROUND(AVG(pain_score), 2)::DOUBLE AS avg_pain_score,
                        ROUND(AVG(thrash_count), 2)::DOUBLE AS avg_thrash_count
                    FROM sessions
                    GROUP BY model_slug, agent
                )
                SELECT
                    model_slug,
                    agent,
                    total_sessions,
                    success_sessions,
                    failed_sessions,
                    http_404_count,
                    avg_pain_score,
                    avg_thrash_count,
                    GREATEST(
                        0,
                        LEAST(
                            10000,
                            CAST(
                                ROUND(10000.0 * success_sessions / GREATEST(total_sessions, 1))
                                AS INTEGER
                            )
                        )
                    )::INTEGER AS hit_rate_bps,
                    CASE
                        WHEN lower(model_slug) LIKE '%flash%'
                            OR lower(model_slug) LIKE '%free%'
                            OR lower(model_slug) LIKE '%coder%'
                        THEN 'bulk_coder'
                        ELSE 'frontier_reasoner'
                    END AS recommended_pool
                FROM agg
                ORDER BY total_sessions DESC, hit_rate_bps DESC, model_slug ASC, agent ASC
            ) TO '{dest.as_posix()}' (FORMAT PARQUET)
            """
        )
        total_sessions_sum = conn.execute(
            "SELECT COALESCE(SUM(total_sessions), 0)::BIGINT FROM read_parquet(?)",
            [str(dest)],
        ).fetchone()[0]
    finally:
        conn.close()
    count, sum_hash = compute_table_checksum(dest)
    return {
        "path": str(dest),
        "rows": count,
        "total_sessions": int(total_sessions_sum),
        "sum_hash": sum_hash,
    }


def build_co_change_pairs(
    repo_dir: Path = DEFAULT_CORPUS_ROOT, output_dir: Path = DEFAULT_OUTPUT_DIR
) -> dict[str, Any]:
    """Mine Gold co_change_pairs from fix/revert commits touching the same files."""
    dest = output_dir / "gold/co_change_pairs.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)

    pair_counts: dict[tuple[str, str], int] = {}
    if (repo_dir / ".git").exists():
        proc = subprocess.run(
            [
                "git",
                "-C",
                str(repo_dir),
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
        if proc.returncode == 0:
            files: set[str] = set()
            for raw_line in proc.stdout.splitlines():
                line = raw_line.strip()
                if not line:
                    continue
                if line.startswith("COMMIT:"):
                    _count_co_change_pairs(files, pair_counts)
                    files = set()
                else:
                    files.add(line)
            _count_co_change_pairs(files, pair_counts)

    conn = duckdb.connect()
    try:
        conn.execute(
            "CREATE TABLE pairs (file_a VARCHAR, file_b VARCHAR, co_change_count BIGINT)"
        )
        rows = [
            (a, b, count)
            for (a, b), count in sorted(
                pair_counts.items(), key=lambda kv: (-kv[1], kv[0][0], kv[0][1])
            )
        ]
        if rows:
            conn.executemany("INSERT INTO pairs VALUES (?, ?, ?)", rows)
        conn.execute(
            f"COPY (SELECT * FROM pairs "
            f"ORDER BY co_change_count DESC, file_a ASC, file_b ASC) "
            f"TO '{dest.as_posix()}' (FORMAT PARQUET)"
        )
    finally:
        conn.close()
    count, sum_hash = compute_table_checksum(dest)
    return {"path": str(dest), "rows": count, "sum_hash": sum_hash}


def _count_co_change_pairs(
    files: set[str], pair_counts: dict[tuple[str, str], int]
) -> None:
    """Count sorted unique file pairs from one commit, skipping oversized merge commits."""
    if len(files) > 25:
        return
    for file_a, file_b in itertools.combinations(sorted(files), 2):
        if file_a < file_b:
            pair_counts[(file_a, file_b)] = pair_counts.get((file_a, file_b), 0) + 1


def validate_mining_candidate(
    candidate: dict[str, Any], silver_parquet: Path, schema_path: Path
) -> tuple[bool, list[str]]:
    """Deterministic $0 gate: checks schema, ref existence, quote match, and secret-free text."""
    errors: list[str] = []
    schema = json.loads(schema_path.read_text(encoding="utf-8"))
    try:
        jsonschema.validate(instance=candidate, schema=schema)
    except jsonschema.ValidationError as exc:
        return False, [f"schema error: {exc.message}"]

    if _contains_unredacted_secret(json.dumps(candidate)):
        errors.append("candidate contains unredacted secret or PII")

    conn = duckdb.connect()
    try:
        refs = [c["ref"] for c in candidate["citations"]]
        placeholders = ", ".join(["?"] * len(refs))
        rows = conn.execute(
            f"SELECT record_id, content_redacted FROM read_parquet(?) "
            f"WHERE record_id IN ({placeholders})",
            [str(silver_parquet), *refs],
        ).fetchall()
    finally:
        conn.close()

    by_ref = {r[0]: _collapse_ws(r[1]) for r in rows}
    for idx, cit in enumerate(candidate["citations"]):
        ref = cit["ref"]
        quote = _collapse_ws(cit["verbatim_quote"])
        if ref not in by_ref:
            errors.append(f"citation[{idx}]: unknown ref {ref!r}")
        elif quote not in by_ref[ref]:
            errors.append(f"citation[{idx}]: verbatim_quote not found in {ref!r}")

    return (len(errors) == 0), errors


def export_mining_shards(output_dir: Path = DEFAULT_OUTPUT_DIR) -> dict[str, Any]:
    """Export two disjoint high-signal shards for parallel bulk_coder Map workers."""
    gold_path = output_dir / "gold/session_signals.parquet"
    batches_dir = output_dir / "batches"
    batches_dir.mkdir(parents=True, exist_ok=True)
    conn = duckdb.connect()
    try:
        rows_a = conn.execute(
            """
            (SELECT record_id AS ref, source_type, title, pain_score,
                    substr(content_redacted, 1, 1000) AS excerpt
             FROM read_parquet(?) WHERE source_type = 'feedback_ledger'
             ORDER BY record_id LIMIT 70)
            UNION ALL
            (SELECT record_id, source_type, title, pain_score,
                    substr(content_redacted, 1, 2500)
             FROM read_parquet(?) WHERE source_type = 'governance_doc'
             ORDER BY record_id LIMIT 5)
            UNION ALL
            (SELECT record_id, source_type, title, pain_score,
                    substr(content_redacted, 1, 800)
             FROM read_parquet(?) WHERE source_type = 'git_commit'
             ORDER BY pain_score DESC, record_id LIMIT 45)
            UNION ALL
            (SELECT record_id, source_type, title, pain_score,
                    substr(content_redacted, 1, 1500)
             FROM read_parquet(?) WHERE source_type = 'opencode_session'
             ORDER BY pain_score DESC, record_id LIMIT 25)
            """,
            [str(gold_path)] * 4,
        ).fetchall()
        rows_b = conn.execute(
            """
            (SELECT record_id AS ref, source_type, title, pain_score,
                    substr(content_redacted, 1, 1500) AS excerpt
             FROM read_parquet(?) WHERE source_type = 'claude_session'
             ORDER BY pain_score DESC, record_id LIMIT 35)
            UNION ALL
            (SELECT record_id, source_type, title, pain_score,
                    substr(content_redacted, 1, 1500)
             FROM read_parquet(?) WHERE source_type = 'opencode_session'
             ORDER BY pain_score DESC, record_id OFFSET 25 LIMIT 30)
            UNION ALL
            (SELECT record_id, source_type, title, pain_score,
                    substr(content_redacted, 1, 800)
             FROM read_parquet(?) WHERE source_type = 'git_commit'
             ORDER BY pain_score DESC, record_id OFFSET 45 LIMIT 30)
            """,
            [str(gold_path)] * 3,
        ).fetchall()
    finally:
        conn.close()

    def _to_dicts(rows: list[tuple[Any, ...]]) -> list[dict[str, Any]]:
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

    shard_a = batches_dir / "shard_a.json"
    shard_b = batches_dir / "shard_b.json"
    data_a, data_b = _to_dicts(rows_a), _to_dicts(rows_b)
    shard_a.write_text(json.dumps(data_a, indent=2), encoding="utf-8")
    shard_b.write_text(json.dumps(data_b, indent=2), encoding="utf-8")
    return {"shard_a": len(data_a), "shard_b": len(data_b)}


def write_learnings_catalog(
    candidates: list[dict[str, Any]],
    output_dir: Path = DEFAULT_OUTPUT_DIR,
) -> Path:
    """Write reduced, verified Gold learnings_catalog.parquet."""
    dest = output_dir / "gold/learnings_catalog.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    conn = duckdb.connect()
    try:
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
    finally:
        conn.close()
    return dest


def score_report(report: dict[str, Any], pass_threshold: float) -> dict[str, Any]:
    """Apply anti-gaming Default-FAIL caps and compute [S_min, S_max] + coverage."""
    hard_gates = report["hard_gates"]
    pillars = report["pillars"]
    p0_fail = sum(1 for g in hard_gates if g["tier"] == "P0" and g["status"] == "FAIL")
    p0_unk = sum(1 for g in hard_gates if g["tier"] == "P0" and g["status"] == "UNKNOWN")
    open_p1 = sum(1 for g in hard_gates if g["tier"] == "P1" and g["status"] != "PASS")

    total_w = sum(float(p["weight"]) for p in pillars) or 1.0
    known_w = sum(float(p["weight"]) for p in pillars if p["score"] is not None)
    coverage = round(known_w / total_w, 4)

    s_min = round(
        sum(
            float(p["weight"]) * (float(p["score"]) if p["score"] is not None else 0.0)
            for p in pillars
        )
        / total_w,
        2,
    )
    s_max = round(
        sum(
            float(p["weight"]) * (float(p["score"]) if p["score"] is not None else 100.0)
            for p in pillars
        )
        / total_w,
        2,
    )

    if p0_fail > 0:
        verdict, eff, grade = "FAIL", min(s_min, 49.0), "F"
    elif p0_unk > 0:
        verdict, eff, grade = "INCOMPLETE", min(s_min, 59.0), "F"
    elif coverage < 0.80:
        verdict, eff, grade = "INCOMPLETE", min(s_min, 69.0), "D"
    elif open_p1 > 0:
        verdict, eff, grade = "WARN", min(s_min, 79.0), "C"
    else:
        eff = s_min
        verdict = "PASS" if eff >= pass_threshold else "WARN"
        grade = "A" if eff >= 90 else "B" if eff >= 80 else "C" if eff >= 70 else "D"

    out = dict(report)
    out.update(
        {
            "verdict": verdict,
            "effective_score": eff,
            "grade": grade,
            "score_interval": [s_min, s_max],
            "evidence_coverage": coverage,
        }
    )
    return out


def render_epic_markdown(epic: dict[str, Any]) -> str:
    """Deterministically render an EpicReport struct into Markdown (never agent prose)."""
    iv, cov = epic["score_interval"], epic["evidence_coverage"]
    lines = [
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
    for g in epic["hard_gates"]:
        lines.append(f"| `{g['id']}` | {g['tier']} | **{g['status']}** | {g['evidence']} |")
    lines += [
        "",
        "## Pillars",
        "| Pillar | Weight | Score | Status | Notes |",
        "| :--- | :---: | :---: | :---: | :--- |",
    ]
    for p in epic["pillars"]:
        lines.append(
            f"| `{p['id']}` | {p['weight']} | {p['score']} | {p['status']} | {p['notes']} |"
        )
    lines += [
        "",
        "## Task Reports",
        "| Task | Verdict | Score | Grade | Gate 0/1/2 |",
        "| :--- | :---: | :---: | :---: | :---: |",
    ]
    for t in epic["task_reports"]:
        sa = t["subtraction_audit"]
        gates = f"{sa['gate0_pass']}/{sa['gate1_pass']}/{sa['gate2_pass']}"
        lines.append(
            f"| `{t['task_id']}` | **{t['verdict']}** | {t['effective_score']} "
            f"| {t['grade']} | `{gates}` |"
        )
    lines += [
        "",
        "## Receipts",
        *[
            f"- `{r['id']}` (`exit {r['exit_code']}` @ `{r['git_sha'][:7]}`): "
            f"`{r['command']}` — {r['summary']}"
            for r in epic["receipts"]
        ],
    ]
    lines += ["", "## Subtraction Summary", epic["subtraction_summary"]]
    return "\n".join(lines) + "\n"


def _load_candidates(path: Path) -> list[dict[str, Any]]:
    raw = json.loads(path.read_text(encoding="utf-8"))
    if isinstance(raw, list):
        return raw
    if isinstance(raw, dict) and isinstance(raw.get("candidates"), list):
        return raw["candidates"]
    raise ValueError("expected JSON list or {'candidates': [...]}")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="hkit-medallion")
    sub = parser.add_subparsers(dest="cmd", required=True)
    sub.add_parser("run")
    sub.add_parser("export-shards")
    mh = sub.add_parser("module-health")
    mh.add_argument("--silver", default=str(DEFAULT_OUTPUT_DIR / "silver/records.parquet"))
    mh.add_argument("--out-dir", default=str(DEFAULT_OUTPUT_DIR))
    ro = sub.add_parser("routing-outcomes")
    ro.add_argument("--silver", default=str(DEFAULT_OUTPUT_DIR / "silver/records.parquet"))
    ro.add_argument("--repo-dir", default=str(DEFAULT_CORPUS_ROOT))
    ro.add_argument("--out-dir", default=str(DEFAULT_OUTPUT_DIR))
    val = sub.add_parser("validate-candidates")
    val.add_argument("files", nargs="+")
    val.add_argument("--silver", default=str(DEFAULT_OUTPUT_DIR / "silver/records.parquet"))
    val.add_argument("--schema", default=str(DEFAULT_SCHEMAS_DIR / "mining_candidate.schema.json"))
    val.add_argument("--strict", action="store_true", help="Exit 1 if any candidate fails")

    red = sub.add_parser("reduce")
    red.add_argument("files", nargs="+")
    red.add_argument("--silver", default=str(DEFAULT_OUTPUT_DIR / "silver/records.parquet"))
    red.add_argument("--schema", default=str(DEFAULT_SCHEMAS_DIR / "mining_candidate.schema.json"))

    rep = sub.add_parser("score-epic")
    rep.add_argument("epic_json")
    rep.add_argument("--out-json", required=True)
    rep.add_argument("--out-md", required=True)
    rep.add_argument("--schemas", default=str(DEFAULT_SCHEMAS_DIR))

    args = parser.parse_args(argv)
    if args.cmd == "run":
        print(json.dumps(run_medallion(), indent=2))
        return 0
    if args.cmd == "export-shards":
        print(json.dumps(export_mining_shards(), indent=2))
        return 0
    if args.cmd == "module-health":
        print(json.dumps(build_module_health(Path(args.silver), Path(args.out_dir)), indent=2))
        return 0
    if args.cmd == "routing-outcomes":
        out_dir = Path(args.out_dir)
        summary = {
            "routing_outcomes": build_routing_outcomes(Path(args.silver), out_dir),
            "co_change_pairs": build_co_change_pairs(Path(args.repo_dir), out_dir),
        }
        print(json.dumps(summary, indent=2))
        return 0
    if args.cmd in ("validate-candidates", "reduce"):
        silver_p, schema_p = Path(args.silver), Path(args.schema)
        accepted, rejected = [], []
        for f in args.files:
            for cand in _load_candidates(Path(f)):
                ok, errs = validate_mining_candidate(cand, silver_p, schema_p)
                if ok:
                    accepted.append(cand)
                else:
                    rejected.append({"candidate_id": cand.get("candidate_id"), "errors": errs})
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
        out = {"accepted": len(accepted), "rejected": len(rejected), "rejections": rejected}
        print(json.dumps(out, indent=2))
        return 1 if (args.strict and (rejected or not accepted)) else 0
    if args.cmd == "score-epic":
        from referencing import Registry, Resource

        raw_epic = json.loads(Path(args.epic_json).read_text(encoding="utf-8"))
        scored_tasks = [score_report(t, 75.0) for t in raw_epic["task_reports"]]
        raw_epic["task_reports"] = scored_tasks
        scored_epic = score_report(raw_epic, 80.0)
        schemas_dir = Path(args.schemas)
        epic_schema = json.loads((schemas_dir / "epic_report.schema.json").read_text("utf-8"))
        task_schema = json.loads((schemas_dir / "task_report.schema.json").read_text("utf-8"))
        reg = Registry().with_resources(
            [
                ("task_report.schema.json", Resource.from_contents(task_schema)),
                (task_schema["$id"], Resource.from_contents(task_schema)),
            ]
        )
        jsonschema.Draft202012Validator(epic_schema, registry=reg).validate(scored_epic)
        Path(args.out_json).parent.mkdir(parents=True, exist_ok=True)
        Path(args.out_json).write_text(json.dumps(scored_epic, indent=2), encoding="utf-8")
        Path(args.out_md).write_text(render_epic_markdown(scored_epic), encoding="utf-8")
        summary = {"verdict": scored_epic["verdict"], "score": scored_epic["effective_score"]}
        print(json.dumps(summary))
        return 0
    return 2


if __name__ == "__main__":
    sys.exit(main())
