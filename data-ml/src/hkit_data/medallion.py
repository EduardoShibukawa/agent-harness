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
EPOCH0 = "1970-01-01T00:00:00Z"
_SECRETS = [ (re.compile(r"sk-[A-Za-z0-9_\-]{10,}"), "[REDACTED_API_KEY]"),
    (re.compile(r"(?i)\bBearer\s+[A-Za-z0-9._\-+/=]{8,}"), "Bearer [REDACTED_TOKEN]"), (re.compile(
        r"(?i)\b(api[_-]?key|token|secret|password|passwd|cookie|session_id|authorization)"
        r"\s*([:=])\s*['\"]?[A-Za-z0-9._\-+/=]{6,}['\"]?"), r"\1\2[REDACTED_SECRET]"),
    (re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}"), "[REDACTED_EMAIL]"),
    (re.compile(r"(?<![A-Za-z0-9_./-])[A-Za-z0-9+/]{257,}={0,2}"), "[TRUNCATED_BLOB]"),
    (re.compile(r"(?<![0-9a-fA-F])[0-9a-fA-F]{257,}(?![0-9a-fA-F])"), "[TRUNCATED_BLOB]"), ]
_CORRECTION = re.compile(
    r"(?i)\b(wrong|instead|revert|stop|errado|não|nao|corrija|faltou|esquec|por que|why did you|"
    r"do not|don't|never|proibido)\b")
_DENY = re.compile( r"(?i)(blocked:|permission denied|exit code 2|exit 2|hook error|atr-d01|"
    r"bypasses|forbidden|denied|eacces)")
_ERROR = re.compile(
    r"(?i)(traceback|assertionerror|syntaxerror|typeerror|sqlite3\.operationalerror|"
    r"non 2xx|failed|error:|exception)")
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
        return datetime.fromisoformat(raw.replace("Z", "+00:00")).astimezone(UTC).strftime(
            "%Y-%m-%dT%H:%M:%SZ")
    except ValueError:
        return EPOCH0
def _collapse_ws(text: str) -> str: return re.sub(r"\s+", " ", text).strip()
def _make_record(
    rid: str, stype: str, sid: str, ts: str, agent: str, model: str, title: str, content: str,
    *, error_count: int = 0, thrash_count: int = 0, deny_count: int = 0,
    user_correction_count: int = 0, rework_count: int = 0, base_pain: int = 0,
    max_chars: int = 24000, ) -> SilverRecord:
    ct, r1 = redact_text(title[:300])
    cr, r2 = redact_text(content[:max_chars])
    pain = (base_pain + error_count * 2 + thrash_count * 3 + deny_count * 4
            + user_correction_count * 4 + rework_count * 2)
    return SilverRecord(
        record_id=rid, source_type=stype, session_id=sid, timestamp_utc=ts, agent=agent,
        model=model, title=ct, content_redacted=cr, error_count=error_count,
        thrash_count=thrash_count, deny_count=deny_count,
        user_correction_count=user_correction_count, rework_count=rework_count,
        pain_score=pain, redaction_count=r1 + r2, )
def _make_quarantine(
    raw_id: str, stype: str, ts: str, error_reason: str, raw_excerpt: str, ) -> QuarantineRecord:
    reason, _ = redact_text(error_reason[:500])
    excerpt, _ = redact_text(raw_excerpt[:1000])
    return QuarantineRecord(raw_id=raw_id, source_type=stype, timestamp_utc=ts,
                            error_reason=reason, raw_excerpt_redacted=excerpt)
def _ingest_feedback_ledger(
    path: Path, silver: list[SilverRecord], quarantine: list[QuarantineRecord], ) -> int:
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
            summary = (f"[{row.get('root_cause_class', '')}] ({row.get('fix_type', '')}) "
                       f"module={row.get('module', '')} "
                       f"enforced_by={row.get('enforced_by', '')} :: {row.get('summary', '')}")
            silver.append(_make_record(
                f"ledger:{row['id']}", "feedback_ledger", str(row.get("session", "")), EPOCH0,
                "harness", "ledger", f"{row['id']}: {row.get('root_cause_class', '')}", summary,
                error_count=1,
                rework_count=1 if "refactor" in str(row.get("fix_type", "")) else 0, base_pain=10,
            ))
        except Exception as exc:
            quarantine.append(_make_quarantine( f"ledger:line:{idx}", "feedback_ledger", EPOCH0,
                f"invalid ledger JSONL: {exc}", line, ))
    return ingested
def _ingest_governance_docs(
    gov_dir: Path, silver: list[SilverRecord], quarantine: list[QuarantineRecord], ) -> int:
    if not gov_dir.exists():
        return 0
    ingested = 0
    for path in sorted(gov_dir.glob("GOV-*.md")):
        ingested += 1
        try:
            text = path.read_text(encoding="utf-8")
            if not text.strip():
                raise ValueError("empty governance doc")
            first = next((ln.lstrip("# ").strip() for ln in text.splitlines() if ln.strip()),
                         path.name)
            silver.append(_make_record(
                f"gov:{path.name}", "governance_doc", path.stem, EPOCH0, "harness", "governance",
                first, text, base_pain=4, max_chars=35000, ))
        except Exception as exc:
            quarantine.append(_make_quarantine( f"gov:{path.name}", "governance_doc", EPOCH0,
                f"governance read failed: {exc}", path.name, ))
    return ingested
def _ingest_git_commits(
    repo_dir: Path, silver: list[SilverRecord], quarantine: list[QuarantineRecord], ) -> int:
    if not (repo_dir / ".git").exists():
        return 0
    proc = subprocess.run(
        ["git", "-C", str(repo_dir), "log", "--grep=^(fix|revert)", "-i", "--extended-regexp",
         "--format=%H%x1f%aI%x1f%s%x1f%b%x1e"], capture_output=True, text=True, check=False, )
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
            quarantine.append(_make_quarantine( f"git:malformed:{ingested}", "git_commit", EPOCH0,
                "malformed git log record", chunk, ))
            continue
        sha, iso_ts, subject = parts[0].strip(), parts[1].strip(), parts[2].strip()
        body = parts[3].strip() if len(parts) > 3 else ""
        silver.append(_make_record(
            f"git:{sha[:12]}", "git_commit", sha, _normalize_iso_utc(iso_ts), "git", "commit",
            subject, f"{subject}\n{body}".strip(), error_count=1,
            rework_count=2 if subject.lower().startswith("revert") else 1, base_pain=5, ))
    return ingested
def _ingest_opencode_db(
    db_path: Path, silver: list[SilverRecord], quarantine: list[QuarantineRecord], ) -> int:
    if not db_path.exists():
        return 0
    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    conn.row_factory = sqlite3.Row
    try:
        sessions = conn.execute(
            "SELECT id, directory, title, agent, model, time_created, idle_outcome, "
            "resume_attempts FROM session_v2 WHERE directory LIKE '%alti%' ORDER BY id" ).fetchall()
        msg_rows = conn.execute(
            "SELECT m.session_id, m.type, m.seq, m.data FROM session_message m "
            "JOIN session_v2 s ON s.id = m.session_id WHERE s.directory LIKE '%alti%' "
            "ORDER BY m.session_id, m.seq" ).fetchall()
    finally:
        conn.close()
    by_session: dict[str, list[tuple[str, int, str]]] = {}
    for row in msg_rows:
        by_session.setdefault(row["session_id"], []).append((row["type"], row["seq"], row["data"]))
    ingested = 0
    for s in sessions:
        ingested += 1
        sid = s["id"]
        counts = dict(errors=1 if s["idle_outcome"] == "failed" else 0,
                      thrash=int(s["resume_attempts"] or 0) + (s["idle_outcome"] == "interrupted"),
                      deny=0, corr=0, rework=0)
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
                    err = payload.get('error') or 'assistant_error'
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
            quarantine.append(_make_quarantine(
                f"opencode:{sid}", "opencode_session", _epoch_ms_to_utc(s["time_created"]),
                f"corrupt opencode message: {exc}", str(s["title"] or sid), ))
            continue
        body = (f"dir={s['directory']} outcome={s['idle_outcome']} title={s['title'] or ''}\n"
                + "\n".join(excerpts))
        silver.append(_make_record(
            f"opencode:{sid}", "opencode_session", sid, _epoch_ms_to_utc(s["time_created"]),
            str(s["agent"] or "opencode"), str(s["model"] or "unknown"),
            str(s["title"] or sid), body, error_count=counts["errors"],
            thrash_count=counts["thrash"], deny_count=counts["deny"],
            user_correction_count=counts["corr"], rework_count=counts["rework"], ))
    return ingested
def _ingest_claude_sessions( claude_dir: Path, glob_pattern: str,
    silver: list[SilverRecord], quarantine: list[QuarantineRecord], ) -> int:
    if not claude_dir.exists():
        return 0
    files = [p for proj in sorted(claude_dir.glob(glob_pattern)) if proj.is_dir()
             for p in sorted(proj.glob("*.jsonl"))]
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
            quarantine.append(_make_quarantine(
                f"claude:{sid}", "claude_session", first_ts or EPOCH0,
                f"invalid claude jsonl: {exc}", fpath.name, ))
            continue
        if title.startswith("Name this chat from the user's first request"):
            counts = dict.fromkeys(counts, 0)
        silver.append(_make_record(
            f"claude:{sid}", "claude_session", sid, first_ts or EPOCH0, "claude", "claude",
            title, f"file={fpath.parent.name}/{fpath.name}\n" + "\n".join(excerpts),
            error_count=counts["errors"], thrash_count=counts["thrash"],
            deny_count=counts["deny"], user_correction_count=counts["corr"],
            rework_count=counts["rework"], ))
    return ingested
def compute_table_checksum(parquet_path: Path) -> tuple[int, str]:
    with duckdb.connect() as conn:
        row = conn.execute(
            "SELECT COUNT(*)::BIGINT, COALESCE(SUM(CAST(hash(t) AS DECIMAL(38,0))), 0)::VARCHAR "
            "FROM read_parquet(?) AS t", [str(parquet_path)], ).fetchone()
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
    "redaction_count INTEGER" )
_QUARANTINE_SCHEMA = ("raw_id VARCHAR, source_type VARCHAR, timestamp_utc VARCHAR, "
                     "error_reason VARCHAR, raw_excerpt_redacted VARCHAR")
def run_medallion(config: BronzeConfig | None = None) -> dict[str, Any]:
    cfg = config or BronzeConfig()
    silver: list[SilverRecord] = []
    quarantine: list[QuarantineRecord] = []
    ingested = 0
    for fn, args in ( (_ingest_feedback_ledger, (cfg.feedback_ledger_path,)),
        (_ingest_governance_docs, (cfg.governance_dir,)),
        (_ingest_git_commits, (cfg.alti_repo_dir,)), (_ingest_opencode_db, (cfg.opencode_db_path,)),
        (_ingest_claude_sessions, (cfg.claude_projects_dir, cfg.claude_glob_pattern)), ):
        ingested += fn(*args, silver, quarantine)
    silver_path = cfg.output_dir / "silver/records.parquet"
    quarantine_path = silver_path.parent / "quarantine.parquet"
    gold_path = cfg.output_dir / "gold/session_signals.parquet"
    _write_parquet_models(silver, _SILVER_SCHEMA, silver_path)
    _write_parquet_models(quarantine, _QUARANTINE_SCHEMA, quarantine_path)
    gold_path.parent.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        conn.execute( f"COPY (SELECT * FROM read_parquet('{silver_path.as_posix()}') "
            "WHERE pain_score > 0 OR source_type IN "
            "('feedback_ledger', 'git_commit', 'governance_doc') "
            f"ORDER BY pain_score DESC, record_id ASC) TO '{gold_path.as_posix()}' "
            "(FORMAT PARQUET)")
        session_ct = ("SELECT COUNT(*) FROM read_parquet(?) "
                      "WHERE source_type IN ('opencode_session', 'claude_session')")
        raw_sessions = conn.execute(session_ct, [str(silver_path)]).fetchone()[0]
        signal_sessions = conn.execute(session_ct, [str(gold_path)]).fetchone()[0]
    noise = (round(100.0 * (raw_sessions - signal_sessions) / raw_sessions, 2)
             if raw_sessions > 0 else 0.0)
    silver_n, silver_hash = compute_table_checksum(silver_path)
    gold_n, gold_hash = compute_table_checksum(gold_path)
    health = build_module_health(silver_path, cfg.output_dir)
    routing = build_routing_outcomes(silver_path, cfg.output_dir)
    copairs = build_co_change_pairs(cfg.alti_repo_dir, cfg.output_dir)
    laya = build_laya_calibration(cfg.output_dir)
    return {
        "bronze_ingested": ingested, "silver_rows": len(silver), "quarantine_rows": len(quarantine),
        "conservation_ok": ingested == len(silver) + len(quarantine),
        "gold_rows": gold_n, "raw_sessions": int(raw_sessions),
        "signal_sessions": int(signal_sessions), "noise_discarded_pct": noise,
        "silver_checksum": {"count": silver_n, "sum_hash": silver_hash},
        "gold_checksum": {"count": gold_n, "sum_hash": gold_hash},
        "module_health": health, "routing_outcomes": routing,
        "co_change_pairs": copairs, "laya_calibration": laya, }
def _copy_sql(sql: str, dest: Path, conn: duckdb.DuckDBPyConnection) -> None:
    conn.execute(f"COPY ({sql}) TO '{dest.as_posix()}' (FORMAT PARQUET)")
_MH_SQL = (
    "WITH tagged AS ( SELECT source_type, CASE WHEN source_type = 'feedback_ledger' AND regexp_extr"
    "act(content_redacted, 'module=([^ ]+)', 1) <> '' THEN regexp_extract(content_redacted, 'module"
    "=([^ ]+)', 1) WHEN source_type = 'opencode_session' AND regexp_extract(content_redacted, 'dir="
    "([^ \\\\n]+)', 1) <> '' THEN regexp_extract(content_redacted, 'dir=([^ \\\\n]+)', 1) WHEN sour"
    "ce_type = 'governance_doc' THEN split_part(record_id, ':', 2) ELSE source_type || ':' || coale"
    "sce(nullif(agent, ''), 'unknown') END AS module_key, pain_score, error_count, thrash_count, de"
    'ny_count, user_correction_count, rework_count FROM read_parquet({0}) ) SELECT module_key, sour'
    'ce_type, COUNT(*)::BIGINT AS record_count, SUM(pain_score)::BIGINT AS total_pain_score, ROUND('
    'AVG(pain_score), 2)::DOUBLE AS avg_pain_score, SUM(error_count)::BIGINT AS total_errors, SUM(t'
    'hrash_count)::BIGINT AS total_thrash, SUM(deny_count)::BIGINT AS total_denies, SUM(user_correc'
    'tion_count)::BIGINT AS total_user_corrections, SUM(rework_count)::BIGINT AS total_rework, ROUN'
    'D((SUM(error_count) + SUM(thrash_count) + SUM(rework_count))::DOUBLE / GREATEST(COUNT(*), 1), '
    '3)::DOUBLE AS defect_density, (SUM(pain_score) + SUM(thrash_count) * 3 + SUM(rework_count) * 4'
    ' + SUM(deny_count) * 2)::BIGINT AS token_tax_index FROM tagged GROUP BY module_key, source_typ'
    'e ORDER BY token_tax_index DESC, module_key ASC, source_type ASC')
def build_module_health(
    silver_parquet: Path, output_dir: Path = DEFAULT_OUTPUT_DIR ) -> dict[str, Any]:
    dest = output_dir / "gold/module_health.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        _copy_sql(_MH_SQL.format(repr(silver_parquet.as_posix())), dest, conn)
    count, sum_hash = compute_table_checksum(dest)
    return {"path": str(dest), "rows": count, "sum_hash": sum_hash}
_ROUTING_SQL = (
    "WITH sessions AS ( SELECT CASE WHEN starts_with(model, '{{') AND json_valid(model) THEN coales"
    "ce(nullif(json_extract_string(model, '$.providerID'), ''), 'unknown') || '/' || CASE WHEN cont"
    "ains(coalesce(json_extract_string(model, '$.id'), ''), '/') THEN json_extract_string(model, '$"
    ".id') ELSE coalesce(nullif(json_extract_string(model, '$.id'), ''), 'unknown') END ELSE model "
    'END AS model_slug, agent, content_redacted, deny_count, pain_score, thrash_count FROM read_par'
    "quet({0}) WHERE source_type IN ('opencode_session', 'claude_session') ), agg AS ( SELECT model"
    "_slug, agent, COUNT(*)::BIGINT AS total_sessions, SUM(CASE WHEN NOT (content_redacted ILIKE '%"
    "outcome=failed%' OR deny_count > 0) THEN 1 ELSE 0 END)::BIGINT AS success_sessions, SUM(CASE W"
    "HEN (content_redacted ILIKE '%outcome=failed%' OR deny_count > 0) THEN 1 ELSE 0 END)::BIGINT A"
    "S failed_sessions, SUM(CASE WHEN (content_redacted ILIKE '%404%' OR content_redacted ILIKE '%n"
    "ot found%' OR content_redacted ILIKE '%non 2xx%') THEN 1 ELSE 0 END)::BIGINT AS http_404_count"
    ', ROUND(AVG(pain_score), 2)::DOUBLE AS avg_pain_score, ROUND(AVG(thrash_count), 2)::DOUBLE AS '
    'avg_thrash_count FROM sessions GROUP BY model_slug, agent ) SELECT model_slug, agent, total_se'
    'ssions, success_sessions, failed_sessions, http_404_count, avg_pain_score, avg_thrash_count, G'
    'REATEST(0, LEAST(10000, CAST(ROUND(10000.0 * success_sessions / GREATEST(total_sessions, 1)) A'
    "S INTEGER)))::INTEGER AS hit_rate_bps, CASE WHEN lower(model_slug) LIKE '%flash%' OR lower(mod"
    "el_slug) LIKE '%free%' OR lower(model_slug) LIKE '%coder%' THEN 'bulk_coder' ELSE 'frontier_re"
    "asoner' END AS recommended_pool FROM agg ORDER BY total_sessions DESC, hit_rate_bps DESC, mode"
    'l_slug ASC, agent ASC')
def build_routing_outcomes(
    silver_parquet: Path, output_dir: Path = DEFAULT_OUTPUT_DIR ) -> dict[str, Any]:
    dest = output_dir / "gold/routing_outcomes.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        _copy_sql(_ROUTING_SQL.format(repr(silver_parquet.as_posix())), dest, conn)
        total_sessions_sum = conn.execute(
            "SELECT COALESCE(SUM(total_sessions), 0)::BIGINT FROM read_parquet(?)", [str(dest)],
        ).fetchone()[0]
    count, sum_hash = compute_table_checksum(dest)
    return {"path": str(dest), "rows": count,
            "total_sessions": int(total_sessions_sum), "sum_hash": sum_hash}
def _count_co_change_pairs( files: set[str], pair_counts: dict[tuple[str, str], int] ) -> None:
    if len(files) > 25:
        return
    for file_a, file_b in itertools.combinations(sorted(files), 2):
        if file_a < file_b:
            pair_counts[(file_a, file_b)] = pair_counts.get((file_a, file_b), 0) + 1
def build_co_change_pairs(
    repo_dir: Path = DEFAULT_CORPUS_ROOT, output_dir: Path = DEFAULT_OUTPUT_DIR ) -> dict[str, Any]:
    dest = output_dir / "gold/co_change_pairs.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    pair_counts: dict[tuple[str, str], int] = {}
    if (repo_dir / ".git").exists():
        proc = subprocess.run( ["git", "-C", str(repo_dir), "log", "--grep=^(fix|revert)", "-i",
             "--extended-regexp", "--name-only", "--format=COMMIT:%H"],
            capture_output=True, text=True, check=False, )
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
    with duckdb.connect() as conn:
        conn.execute("CREATE TABLE pairs (file_a VARCHAR, file_b VARCHAR, co_change_count BIGINT)")
        rows = [(a, b, c) for (a, b), c in sorted(
            pair_counts.items(), key=lambda kv: (-kv[1], kv[0][0], kv[0][1]))]
        if rows:
            conn.executemany("INSERT INTO pairs VALUES (?, ?, ?)", rows)
        conn.execute(
            f"COPY (SELECT * FROM pairs ORDER BY co_change_count DESC, file_a ASC, file_b ASC) "
            f"TO '{dest.as_posix()}' (FORMAT PARQUET)")
    count, sum_hash = compute_table_checksum(dest)
    return {"path": str(dest), "rows": count, "sum_hash": sum_hash}
def validate_mining_candidate(
    candidate: dict[str, Any], silver_parquet: Path, schema_path: Path ) -> tuple[bool, list[str]]:
    errors: list[str] = []
    try:
        jsonschema.validate(instance=candidate,
                            schema=json.loads(schema_path.read_text(encoding="utf-8")))
    except jsonschema.ValidationError as exc:
        return False, [f"schema error: {exc.message}"]
    if _contains_unredacted_secret(json.dumps(candidate)):
        errors.append("candidate contains unredacted secret or PII")
    with duckdb.connect() as conn:
        refs = [c["ref"] for c in candidate["citations"]]
        ph = ", ".join(["?"] * len(refs))
        rows = conn.execute(
            f"SELECT record_id, content_redacted FROM read_parquet(?) WHERE record_id IN ({ph})",
            [str(silver_parquet), *refs], ).fetchall()
    by_ref = {r[0]: _collapse_ws(r[1]) for r in rows}
    for idx, cit in enumerate(candidate["citations"]):
        ref, quote = cit["ref"], _collapse_ws(cit["verbatim_quote"])
        if ref not in by_ref:
            errors.append(f"citation[{idx}]: unknown ref {ref!r}")
        elif quote not in by_ref[ref]:
            errors.append(f"citation[{idx}]: verbatim_quote not found in {ref!r}")
    return (not errors), errors
_SHARD_A_SQL = (
    '(SELECT record_id AS ref, source_type, title, pain_score, substr(content_redacted, 1, 1000) AS'
    " excerpt FROM read_parquet({0}) WHERE source_type = 'feedback_ledger' ORDER BY record_id LIMIT"
    ' 70) UNION ALL (SELECT record_id, source_type, title, pain_score, substr(content_redacted, 1, '
    "2500) FROM read_parquet({0}) WHERE source_type = 'governance_doc' ORDER BY record_id LIMIT 5) "
    'UNION ALL (SELECT record_id, source_type, title, pain_score, substr(content_redacted, 1, 800) '
    "FROM read_parquet({0}) WHERE source_type = 'git_commit' ORDER BY pain_score DESC, record_id LI"
    'MIT 45) UNION ALL (SELECT record_id, source_type, title, pain_score, substr(content_redacted, '
    "1, 1500) FROM read_parquet({0}) WHERE source_type = 'opencode_session' ORDER BY pain_score DES"
    'C, record_id LIMIT 25)')
_SHARD_B_SQL = (
    '(SELECT record_id AS ref, source_type, title, pain_score, substr(content_redacted, 1, 1500) AS'
    " excerpt FROM read_parquet({0}) WHERE source_type = 'claude_session' ORDER BY pain_score DESC,"
    ' record_id LIMIT 35) UNION ALL (SELECT record_id, source_type, title, pain_score, substr(conte'
    "nt_redacted, 1, 1500) FROM read_parquet({0}) WHERE source_type = 'opencode_session' ORDER BY p"
    'ain_score DESC, record_id OFFSET 25 LIMIT 30) UNION ALL (SELECT record_id, source_type, title,'
    " pain_score, substr(content_redacted, 1, 800) FROM read_parquet({0}) WHERE source_type = 'git_"
    "commit' ORDER BY pain_score DESC, record_id OFFSET 45 LIMIT 30)")
def export_mining_shards(output_dir: Path = DEFAULT_OUTPUT_DIR) -> dict[str, Any]:
    gold_path = output_dir / "gold/session_signals.parquet"
    batches_dir = output_dir / "batches"
    batches_dir.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        q = repr(gold_path.as_posix())
        rows_a = conn.execute(_SHARD_A_SQL.format(q)).fetchall()
        rows_b = conn.execute(_SHARD_B_SQL.format(q)).fetchall()
    def to_dicts(rows: list[tuple[Any, ...]]) -> list[dict[str, Any]]:
        return [{"ref": r[0], "source_type": r[1], "title": r[2],
                 "pain_score": int(r[3]), "excerpt": r[4]} for r in rows]
    data_a, data_b = to_dicts(rows_a), to_dicts(rows_b)
    (batches_dir / "shard_a.json").write_text(json.dumps(data_a, indent=2), encoding="utf-8")
    (batches_dir / "shard_b.json").write_text(json.dumps(data_b, indent=2), encoding="utf-8")
    return {"shard_a": len(data_a), "shard_b": len(data_b)}
def write_learnings_catalog(
    candidates: list[dict[str, Any]], output_dir: Path = DEFAULT_OUTPUT_DIR, ) -> Path:
    dest = output_dir / "gold/learnings_catalog.parquet"
    dest.parent.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        conn.execute( "CREATE TABLE catalog (candidate_id VARCHAR, pain_category VARCHAR, "
            "scope_classification VARCHAR, severity VARCHAR, frequency_count INTEGER, "
            "title VARCHAR, summary VARCHAR, proposed_mitigation VARCHAR, "
            "citation_refs VARCHAR, citations_json VARCHAR)")
        rows = [(c["candidate_id"], c["pain_category"], c["scope_classification"],
                 c["severity"], int(c["frequency_count"]), c["title"], c["summary"],
                 c["proposed_mitigation"], ",".join(cit["ref"] for cit in c["citations"]),
                 json.dumps(c["citations"])) for c in candidates]
        if rows:
            conn.executemany("INSERT INTO catalog VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", rows)
        conn.execute(f"COPY (SELECT * FROM catalog ORDER BY severity ASC, frequency_count DESC) "
                     f"TO '{dest.as_posix()}' (FORMAT PARQUET)")
    return dest
def score_report(report: dict[str, Any], pass_threshold: float) -> dict[str, Any]:
    gates, pillars = report["hard_gates"], report["pillars"]
    p0f = sum(g["tier"] == "P0" and g["status"] == "FAIL" for g in gates)
    p0u = sum(g["tier"] == "P0" and g["status"] == "UNKNOWN" for g in gates)
    p1open = sum(g["tier"] == "P1" and g["status"] != "PASS" for g in gates)
    total_w = sum(float(p["weight"]) for p in pillars) or 1.0
    known_w = sum(float(p["weight"]) for p in pillars if p["score"] is not None)
    def sv(hi: float) -> float:
        return round(sum(float(p["weight"]) * (float(p["score"]) if p["score"] is not None else hi)
                         for p in pillars) / total_w, 2)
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
    return {**report, "verdict": verdict, "effective_score": eff, "grade": grade,
            "score_interval": [s_min, s_max], "evidence_coverage": cov}
def render_epic_markdown(epic: dict[str, Any]) -> str:
    iv, cov = epic["score_interval"], epic["evidence_coverage"]
    out = [f"# EpicReport — `{epic['epic_id']}`", "", f"- **Git SHA:** `{epic['git_sha']}`",
           f"- **Verdict:** **{epic['verdict']}** | **Score:** `{epic['effective_score']}` "
           f"(`{epic['grade']}`)", f"- **Score Interval:** `{iv}` | **Evidence Coverage:** `{cov}`",
           f"- **Top Findings:** `{epic['top_findings_path']}`", "",
           "## Hard Gates", "| Gate | Tier | Status | Evidence |",
           "| :--- | :---: | :---: | :--- |"]
    out += [f"| `{g['id']}` | {g['tier']} | **{g['status']}** | {g['evidence']} |"
            for g in epic["hard_gates"]]
    out += ["", "## Pillars", "| Pillar | Weight | Score | Status | Notes |",
            "| :--- | :---: | :---: | :---: | :--- |"]
    out += [f"| `{p['id']}` | {p['weight']} | {p['score']} | {p['status']} | {p['notes']} |"
            for p in epic["pillars"]]
    out += ["", "## Task Reports", "| Task | Verdict | Score | Grade | Gate 0/1/2 |",
            "| :--- | :---: | :---: | :---: | :---: |"]
    for t in epic["task_reports"]:
        sa = t["subtraction_audit"]
        gates = f"{sa['gate0_pass']}/{sa['gate1_pass']}/{sa['gate2_pass']}"
        out.append(f"| `{t['task_id']}` | **{t['verdict']}** | {t['effective_score']} "
                   f"| {t['grade']} | `{gates}` |")
    out += ["", "## Receipts", *[f"- `{r['id']}` (`exit {r['exit_code']}` @ `{r['git_sha'][:7]}`): "
              f"`{r['command']}` — {r['summary']}" for r in epic["receipts"]],
            "", "## Subtraction Summary", epic["subtraction_summary"]]
    return "\n".join(out) + "\n"
def build_laya_calibration(output_dir: Path = DEFAULT_OUTPUT_DIR) -> dict[str, Any]:
    routing = output_dir / "gold/routing_outcomes.parquet"
    signals = output_dir / "gold/session_signals.parquet"
    sample_size, err, thrash, deny, rework, fail_rate = 0, 0.0, 0.0, 0.0, 0.0, 0.0
    with duckdb.connect() as conn:
        if routing.exists():
            row = conn.execute( "SELECT COALESCE(SUM(total_sessions), 0), "
                "COALESCE(AVG(avg_pain_score), 0), COALESCE(AVG(avg_thrash_count), 0), "
                "COALESCE(AVG(http_404_count), 0), COALESCE(SUM(failed_sessions), 0), "
                "COALESCE(SUM(total_sessions), 0) FROM read_parquet(?)", [str(routing)],
            ).fetchone()
            sample_size, err, thrash, deny = int(row[0]), row[1], row[2], row[3]
            fail_rate = row[4] / row[5] if row[5] else 0.0
        elif signals.exists():
            row = conn.execute(
                "SELECT COUNT(*), COALESCE(AVG(pain_score), 0), COALESCE(AVG(thrash_count), 0), "
                "COALESCE(AVG(deny_count), 0), COALESCE(AVG(rework_count), 0), "
                "SUM(CASE WHEN pain_score > 0 THEN 1 ELSE 0 END) FROM read_parquet(?)",
                [str(signals)], ).fetchone()
            sample_size, err, thrash, deny, rework = int(row[0]), row[1], row[2], row[3], row[4]
            fail_rate = row[5] / row[0] if row[0] else 0.0
    signal = err + thrash + deny + rework + fail_rate * 100
    def _bps(p: float) -> int:
        return max(500, min(10000, int(500 + 500 * p / signal) if signal > 0 else 500))
    w = [round(_bps(x)) for x in (err, thrash, deny, rework)]
    payload = {"mode": "escalate_only", "sample_size": sample_size}
    for key in ("error", "thrash", "deny", "rework"):
        payload[key + "_weight"] = payload[key + "_weight_bps"] = w.pop(0)
    payload["escalate_threshold_bps"] = max(
        payload[k + "_weight"] for k in ("error", "thrash", "deny", "rework"))
    for name in ("laya_weights.json", "laya_calibration.json"):
        dest = output_dir / "gold" / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    return payload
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
    lc = sub.add_parser("laya-calibrate")
    lc.add_argument("--out-dir", default=str(DEFAULT_OUTPUT_DIR))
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
    if args.cmd in ("run", "laya-calibrate"):
        out = run_medallion() if args.cmd == "run" else build_laya_calibration( Path(args.out_dir))
        print(json.dumps(out, indent=2))
        return 0
    if args.cmd == "export-shards":
        print(json.dumps(export_mining_shards(), indent=2))
        return 0
    if args.cmd == "module-health":
        print(json.dumps(build_module_health(Path(args.silver), Path(args.out_dir)), indent=2))
        return 0
    if args.cmd == "routing-outcomes":
        out_dir = Path(args.out_dir)
        print(json.dumps({ "routing_outcomes": build_routing_outcomes(Path(args.silver), out_dir),
            "co_change_pairs": build_co_change_pairs(Path(args.repo_dir), out_dir), }, indent=2))
        return 0
    if args.cmd in ("validate-candidates", "reduce"):
        silver_p, schema_p = Path(args.silver), Path(args.schema)
        accepted, rejected = [], []
        for f in args.files:
            for cand in _load_candidates(Path(f)):
                ok, errs = validate_mining_candidate(cand, silver_p, schema_p)
                (accepted if ok else rejected).append(
                    cand if ok else {"candidate_id": cand.get("candidate_id"), "errors": errs})
        if args.cmd == "reduce":
            dest = write_learnings_catalog(accepted, silver_p.parent.parent)
            print(json.dumps({"accepted": len(accepted), "rejected": len(rejected),
                              "rejections": rejected, "catalog": str(dest)}, indent=2))
            return 0 if accepted else 1
        print(json.dumps({"accepted": len(accepted), "rejected": len(rejected),
                          "rejections": rejected}, indent=2))
        return 1 if (args.strict and (rejected or not accepted)) else 0
    if args.cmd == "score-epic":
        from referencing import Registry, Resource
        raw = json.loads(Path(args.epic_json).read_text(encoding="utf-8"))
        raw["task_reports"] = [score_report(t, 75.0) for t in raw["task_reports"]]
        scored = score_report(raw, 80.0)
        sd = Path(args.schemas)
        epic_schema = json.loads((sd / "epic_report.schema.json").read_text("utf-8"))
        task_schema = json.loads((sd / "task_report.schema.json").read_text("utf-8"))
        reg = Registry().with_resources([
            ("task_report.schema.json", Resource.from_contents(task_schema)),
            (task_schema["$id"], Resource.from_contents(task_schema)), ])
        jsonschema.Draft202012Validator(epic_schema, registry=reg).validate(scored)
        Path(args.out_json).parent.mkdir(parents=True, exist_ok=True)
        Path(args.out_json).write_text(json.dumps(scored, indent=2), encoding="utf-8")
        Path(args.out_md).write_text(render_epic_markdown(scored), encoding="utf-8")
        print(json.dumps({"verdict": scored["verdict"], "score": scored["effective_score"]}))
        return 0
    return 2
if __name__ == "__main__":
    sys.exit(main())



