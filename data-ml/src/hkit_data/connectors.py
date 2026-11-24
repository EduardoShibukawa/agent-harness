"""Bronze RO connectors for OpenCode, Claude, Antigravity, Pi, and hkit telemetry."""

from __future__ import annotations

import json
import re
import sqlite3
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from hkit_data.medallion import QuarantineRecord, SilverRecord

_USER_REQ_RE = re.compile(r"</?USER_REQUEST>", re.IGNORECASE)
_BOT_PATH_RE = re.compile(r"\.orca/bots/([A-Za-z0-9][A-Za-z0-9._-]*)")
_BOT_DIRNAME_RE = re.compile(r"\.orca-bots-([A-Za-z0-9][A-Za-z0-9._-]*)")


def _detect_bot_slug(text: str) -> str | None:
    """Extract the `<slug>` from a Pi path/cwd referencing ~/.orca/bots/<slug>."""
    for pattern in (_BOT_PATH_RE, _BOT_DIRNAME_RE):
        match = pattern.search(text)
        if match:
            return match.group(1)
    return None


def _clip_redacted(text: str, limit: int = 256) -> str:
    from hkit_data.medallion import redact_text

    if not text:
        return ""
    redacted, _ = redact_text(text)
    return redacted[:limit]


def _ingest_opencode_db(
    db_path: Path,
    silver: list[SilverRecord],
    quarantine: list[QuarantineRecord],
    *,
    project_filter: str | None = "alti",
    all_projects: bool = False,
) -> int:
    from hkit_data.medallion import (
        _CORRECTION,
        _epoch_ms_to_utc,
        _make_quarantine,
        _make_record,
        deny_signal,
    )

    if not db_path.exists():
        return 0
    session_sql = (
        "SELECT id, directory, title, agent, model, time_created, idle_outcome, "
        "resume_attempts FROM session_v2"
    )
    message_sql = (
        "SELECT m.session_id, m.type, m.seq, m.data FROM session_message m "
        "JOIN session_v2 s ON s.id = m.session_id"
    )
    params: list[str] = []
    if not all_projects and project_filter:
        session_sql += " WHERE lower(directory) LIKE ?"
        message_sql += " WHERE lower(s.directory) LIKE ?"
        params = [f"%{project_filter.lower()}%"]
    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    conn.row_factory = sqlite3.Row
    try:
        sessions = conn.execute(session_sql + " ORDER BY id", params).fetchall()
        msg_rows = conn.execute(message_sql + " ORDER BY m.session_id, m.seq", params).fetchall()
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
                    excerpts.append(f"[ERR] {_clip_redacted(json.dumps(err))}")
                if mtype == "user":
                    utext = str(payload.get("text") or "").strip()
                    if user_turns > 0 and utext and _CORRECTION.search(utext):
                        counts["corr"] += 1
                        excerpts.append(f"[USER_CORR] {_clip_redacted(utext)}")
                    elif user_turns == 0 and utext:
                        excerpts.append(f"[PROMPT] {_clip_redacted(utext, 220)}")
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
                            msg = json.dumps(err_obj) if err_obj else out_txt
                            sig = msg[:80]
                            seen_err[sig] = seen_err.get(sig, 0) + 1
                            if seen_err[sig] >= 2:
                                counts["thrash"] += 1
                            if deny_signal(msg):
                                counts["deny"] += 1
                            excerpts.append(f"[TOOL:{tname}] {_clip_redacted(msg)}")
                    elif ctype == "text":
                        txt = str(item.get("text") or "")
                        if deny_signal(txt):
                            counts["deny"] += 1
                            excerpts.append(f"[TEXT_DENY] {_clip_redacted(txt)}")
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
    glob_pattern: str | None,
    silver: list[SilverRecord],
    quarantine: list[QuarantineRecord],
    *,
    project_filter: str | None = None,
    all_projects: bool = False,
) -> int:
    from hkit_data.medallion import (
        _CORRECTION,
        _ERROR,
        EPOCH0,
        _make_quarantine,
        _make_record,
        _normalize_iso_utc,
        deny_signal,
    )

    if not claude_dir.exists():
        return 0
    if all_projects:
        effective_glob = "*"
    elif glob_pattern:
        effective_glob = glob_pattern
    elif project_filter:
        effective_glob = f"*{project_filter}*"
    else:
        effective_glob = "*"
    files = [
        p
        for proj in sorted(claude_dir.glob(effective_glob))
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
                            excerpts.append(f"[PROMPT] {_clip_redacted(content, 220)}")
                        elif _CORRECTION.search(content):
                            counts["corr"] += 1
                            excerpts.append(f"[USER_CORR] {_clip_redacted(content)}")
                        user_turns += 1
                    elif isinstance(content, list):
                        for item in content:
                            if not isinstance(item, dict):
                                continue
                            if item.get("type") == "text":
                                txt = str(item.get("text") or "")
                                if user_turns == 0 and title == sid and txt.strip():
                                    title = txt.splitlines()[0][:120]
                                    excerpts.append(f"[PROMPT] {_clip_redacted(txt, 220)}")
                                elif user_turns > 0 and _CORRECTION.search(txt):
                                    counts["corr"] += 1
                                    excerpts.append(f"[USER_CORR] {_clip_redacted(txt)}")
                            elif item.get("type") == "tool_result" and item.get("is_error"):
                                counts["errors"] += 1
                                cerr = str(item.get("content") or "")
                                sig = cerr[:80]
                                seen[sig] = seen.get(sig, 0) + 1
                                if seen[sig] >= 2:
                                    counts["thrash"] += 1
                                if deny_signal(cerr):
                                    counts["deny"] += 1
                                excerpts.append(f"[TOOL_ERR] {_clip_redacted(cerr)}")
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


def _discover_agy_transcripts(brain_dir: Path) -> list[tuple[str, Path]]:
    if not brain_dir.exists():
        return []
    found: list[tuple[str, Path]] = []
    for conv_dir in sorted(p for p in brain_dir.iterdir() if p.is_dir()):
        flat = conv_dir / "transcript.jsonl"
        nested = conv_dir / ".system_generated/logs/transcript.jsonl"
        if flat.is_file():
            found.append((conv_dir.name, flat))
        elif nested.is_file():
            found.append((conv_dir.name, nested))
    return found


def _ingest_antigravity_sessions(
    brain_dir: Path,
    project_filter: str | None,
    all_projects: bool,
    silver: list[SilverRecord],
    quarantine: list[QuarantineRecord],
) -> int:
    from hkit_data.medallion import (
        _CORRECTION,
        EPOCH0,
        _make_quarantine,
        _make_record,
        _normalize_iso_utc,
        deny_signal,
    )

    ingested = 0
    for conv_id, fpath in _discover_agy_transcripts(brain_dir):
        raw_text = fpath.read_text(encoding="utf-8", errors="replace")
        if not all_projects and project_filter and project_filter.lower() not in raw_text.lower():
            continue
        ingested += 1
        counts = dict(errors=0, thrash=0, deny=0, corr=0, rework=0)
        excerpts: list[str] = []
        first_ts: str | None = None
        model = "antigravity"
        title = conv_id
        user_turns = 0
        seen_err: dict[str, int] = {}
        try:
            lines = [ln for ln in raw_text.splitlines() if ln.strip()]
            if not lines:
                raise ValueError("empty agy transcript")
            for raw_line in lines:
                entry = json.loads(raw_line)
                if not isinstance(entry, dict):
                    raise ValueError("non-object AGY JSONL row")
                if first_ts is None and entry.get("created_at"):
                    first_ts = _normalize_iso_utc(str(entry["created_at"]))
                if entry.get("model"):
                    model = str(entry["model"])
                etype = str(entry.get("type") or "")
                status = str(entry.get("status") or "")
                content = str(entry.get("content") or "")
                err_txt = str(entry.get("error") or "")
                if etype == "USER_INPUT":
                    clean_user = _USER_REQ_RE.sub("", content).strip()
                    if user_turns == 0 and clean_user:
                        title = clean_user.splitlines()[0][:120]
                        excerpts.append(f"[PROMPT] {_clip_redacted(clean_user, 220)}")
                    elif user_turns > 0 and clean_user and _CORRECTION.search(clean_user):
                        counts["corr"] += 1
                        excerpts.append(f"[USER_CORR] {_clip_redacted(clean_user)}")
                    user_turns += 1
                if status == "ERROR" or err_txt:
                    counts["errors"] += 1
                    msg = err_txt or content
                    sig = msg[:80]
                    seen_err[sig] = seen_err.get(sig, 0) + 1
                    if seen_err[sig] >= 2:
                        counts["thrash"] += 1
                    if deny_signal(msg):
                        counts["deny"] += 1
                    excerpts.append(f"[AGY_ERR] {_clip_redacted(msg)}")
                elif deny_signal(content):
                    counts["deny"] += 1
                    excerpts.append(f"[AGY_DENY] {_clip_redacted(content)}")
                tool_calls = entry.get("tool_calls")
                if isinstance(tool_calls, list):
                    for tc in tool_calls:
                        if isinstance(tc, dict) and tc.get("name") in ("edit_file", "write_file"):
                            counts["rework"] += 1
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    f"agy:{conv_id}",
                    "agy_session",
                    first_ts or EPOCH0,
                    f"invalid agy transcript: {exc}",
                    raw_text[:1000],
                )
            )
            continue
        silver.append(
            _make_record(
                f"agy:{conv_id}",
                "agy_session",
                conv_id,
                first_ts or EPOCH0,
                "antigravity",
                model,
                title,
                f"conv={conv_id}\n" + "\n".join(excerpts),
                error_count=counts["errors"],
                thrash_count=counts["thrash"],
                deny_count=counts["deny"],
                user_correction_count=counts["corr"],
                rework_count=max(0, counts["rework"] - 2),
            )
        )
    return ingested


def _ingest_pi_sessions(
    pi_dir: Path,
    project_filter: str | None,
    all_projects: bool,
    silver: list[SilverRecord],
    quarantine: list[QuarantineRecord],
) -> int:
    from hkit_data.medallion import (
        _CORRECTION,
        EPOCH0,
        _make_quarantine,
        _make_record,
        _normalize_iso_utc,
        deny_signal,
    )

    if not pi_dir.exists():
        return 0
    ingested = 0
    for fpath in sorted(pi_dir.rglob("*.jsonl")):
        raw_text = fpath.read_text(encoding="utf-8", errors="replace")
        scope_blob = f"{fpath.parent.name}\n{raw_text}"
        bot_slug = _detect_bot_slug(scope_blob)
        is_bot_session = bot_slug is not None
        if (
            not all_projects
            and project_filter
            and not is_bot_session
            and project_filter.lower() not in scope_blob.lower()
        ):
            continue
        ingested += 1
        sid = fpath.stem
        counts = dict(errors=0, thrash=0, deny=0, corr=0, rework=0)
        excerpts: list[str] = []
        first_ts: str | None = None
        model = "pi"
        title = sid
        cwd = ""
        user_turns = 0
        seen_err: dict[str, int] = {}
        seen_edit: dict[str, int] = {}
        try:
            lines = [ln for ln in raw_text.splitlines() if ln.strip()]
            if not lines:
                raise ValueError("empty pi session jsonl")
            for raw_line in lines:
                entry = json.loads(raw_line)
                if not isinstance(entry, dict):
                    raise ValueError("non-object Pi JSONL row")
                if first_ts is None and entry.get("timestamp"):
                    first_ts = _normalize_iso_utc(str(entry["timestamp"]))
                etype = entry.get("type")
                if etype == "session":
                    sid = str(entry.get("id") or sid)
                    cwd = str(entry.get("cwd") or cwd)
                elif etype == "model_change" and entry.get("modelId"):
                    prov = str(entry.get("provider") or "pi")
                    model = f"{prov}/{entry['modelId']}"
                elif etype == "message" and isinstance(entry.get("message"), dict):
                    msg = entry["message"]
                    if msg.get("model"):
                        prov = str(msg.get("provider") or "pi")
                        model = f"{prov}/{msg['model']}"
                    role = str(msg.get("role") or "")
                    text_parts = []
                    content = msg.get("content")
                    if isinstance(content, str):
                        text_parts.append(content)
                    elif isinstance(content, list):
                        for item in content:
                            if not isinstance(item, dict):
                                continue
                            if item.get("text"):
                                text_parts.append(str(item["text"]))
                            if item.get("type") == "toolCall" and item.get("name") in (
                                "edit",
                                "write",
                            ):
                                args = item.get("arguments")
                                target = ""
                                if isinstance(args, dict):
                                    target = str(
                                        args.get("path")
                                        or args.get("file_path")
                                        or args.get("filename")
                                        or ""
                                    )
                                if target:
                                    seen_edit[target] = seen_edit.get(target, 0) + 1
                                    # ≥3 edits/writes to one file signal rework.
                                    if seen_edit[target] >= 3:
                                        counts["rework"] += 1
                    joined = "\n".join(text_parts).strip()
                    if role == "user" and joined:
                        if user_turns == 0:
                            title = joined.splitlines()[0][:120]
                            excerpts.append(f"[PROMPT] {_clip_redacted(joined, 220)}")
                        elif _CORRECTION.search(joined):
                            counts["corr"] += 1
                            excerpts.append(f"[USER_CORR] {_clip_redacted(joined)}")
                        user_turns += 1
                    stop_reason = str(msg.get("stopReason") or "")
                    err_msg = str(msg.get("errorMessage") or "")
                    if msg.get("isError") or stop_reason in ("error", "aborted") or err_msg:
                        counts["errors"] += 1
                        detail = err_msg or joined or stop_reason
                        sig = detail[:80]
                        seen_err[sig] = seen_err.get(sig, 0) + 1
                        if seen_err[sig] >= 2:
                            counts["thrash"] += 1
                        if deny_signal(detail):
                            counts["deny"] += 1
                        excerpts.append(f"[PI_ERR] {_clip_redacted(detail)}")
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    f"pi:{sid}",
                    "pi_session",
                    first_ts or EPOCH0,
                    f"invalid pi jsonl: {exc}",
                    raw_text[:1000],
                )
            )
            continue
        silver.append(
            _make_record(
                f"pi:{sid}",
                "pi_session",
                sid,
                first_ts or EPOCH0,
                f"bot:{bot_slug}" if bot_slug else "pi",
                model,
                title,
                f"cwd={cwd or fpath.parent.name}\n" + "\n".join(excerpts),
                error_count=counts["errors"],
                thrash_count=counts["thrash"],
                deny_count=counts["deny"],
                user_correction_count=counts["corr"],
                rework_count=counts["rework"],
            )
        )
    return ingested


def _ingest_hkit_telemetry(
    storage_dir: Path | None,
    silver: list[SilverRecord],
    quarantine: list[QuarantineRecord],
) -> int:
    from hkit_data.medallion import EPOCH0, _make_quarantine, _make_record, _normalize_iso_utc

    if storage_dir is None or not storage_dir.exists():
        return 0
    ingested = 0
    receipts_dir = storage_dir / "receipts"
    if receipts_dir.exists():
        for rpath in sorted(receipts_dir.glob("*.json")):
            ingested += 1
            raw_text = rpath.read_text(encoding="utf-8", errors="replace")
            try:
                data = json.loads(raw_text)
                if not isinstance(data, dict) or not data.get("receipt_id"):
                    raise ValueError("missing receipt_id")
                verdict = str(data.get("verdict") or "UNKNOWN")
                failed = int(data.get("tests_failed") or 0)
                ratchet = str(data.get("ratchet_status") or "SKIPPED")
                errors = failed + (1 if verdict != "PASS" and failed == 0 else 0)
                denies = 1 if ratchet == "FAIL" else 0
                summary = f"{data.get('command', '')} :: {data.get('summary', '')}"
                silver.append(
                    _make_record(
                        f"hkit:receipt:{rpath.stem}",
                        "hkit_receipt",
                        str(data["receipt_id"]),
                        _normalize_iso_utc(str(data.get("timestamp_utc") or "")),
                        "hkit",
                        "verifier",
                        f"{data['receipt_id']} ({verdict})",
                        _clip_redacted(summary),
                        error_count=errors,
                        deny_count=denies,
                    )
                )
            except Exception as exc:
                quarantine.append(
                    _make_quarantine(
                        f"hkit:receipt:{rpath.stem}",
                        "hkit_receipt",
                        EPOCH0,
                        f"invalid hkit receipt: {exc}",
                        raw_text[:1000],
                    )
                )
    history_path = receipts_dir / "history.jsonl"
    if history_path.exists():
        lines = history_path.read_text(encoding="utf-8", errors="replace").splitlines()
        for line_no, line in enumerate(lines, 1):
            if not line.strip():
                continue
            ingested += 1
            try:
                data = json.loads(line)
                if not isinstance(data, dict) or not data.get("receipt_id"):
                    raise ValueError("missing receipt_id")
                verdict = str(data.get("verdict") or "UNKNOWN")
                failed = int(data.get("tests_failed") or 0)
                summary = f"{data.get('command', '')} :: {data.get('summary', '')}"
                silver.append(
                    _make_record(
                        f"hkit:history:{line_no}:{data['receipt_id']}",
                        "hkit_receipt",
                        str(data["receipt_id"]),
                        _normalize_iso_utc(str(data.get("timestamp_utc") or "")),
                        "hkit",
                        "verifier",
                        f"{data['receipt_id']} ({verdict})",
                        _clip_redacted(summary),
                        error_count=failed + (1 if verdict != "PASS" and failed == 0 else 0),
                        deny_count=1 if str(data.get("ratchet_status") or "") == "FAIL" else 0,
                    )
                )
            except Exception as exc:
                quarantine.append(
                    _make_quarantine(
                        f"hkit:history:line:{line_no}",
                        "hkit_receipt",
                        EPOCH0,
                        f"invalid hkit receipt history line: {exc}",
                        line,
                    )
                )
    hook_state_path = storage_dir / "hook_state.json"
    if hook_state_path.exists():
        ingested += 1
        raw_text = hook_state_path.read_text(encoding="utf-8", errors="replace")
        try:
            st = json.loads(raw_text)
            if not isinstance(st, dict):
                raise ValueError("hook_state must be JSON object")
            silver.append(
                _make_record(
                    "hkit:hook_state",
                    "hkit_hook_state",
                    "hook_state",
                    EPOCH0,
                    "hkit",
                    "hooks",
                    "hook_state.json telemetry",
                    f"last_sig={_clip_redacted(str(st.get('last_failure_signature') or 'none'))}",
                    error_count=int(st.get("consecutive_failures") or 0),
                    thrash_count=int(st.get("thrash_count") or 0),
                    deny_count=int(st.get("total_denies") or 0),
                    rework_count=int(st.get("rework_count") or 0),
                )
            )
        except Exception as exc:
            quarantine.append(
                _make_quarantine(
                    "hkit:hook_state",
                    "hkit_hook_state",
                    EPOCH0,
                    f"invalid hook_state.json: {exc}",
                    raw_text[:1000],
                )
            )
    return ingested
