"""SPEC-H35 AC-3 — passive process-fidelity telemetry without ``tool_spans``.

Joins the allowlisted hook-event log with read-only Bronze session sources to
recover ``test_first`` / ``red_observed`` / ``red_before_green`` per session.
Pain scoring and redaction are delegated to :mod:`hkit_data.medallion` so this
module never duplicates a secret regex or reintroduces the ``pain_score > 0``
survivorship filter of ``medallion.py:583``.
"""

from __future__ import annotations

import argparse
import json
import re
import sqlite3
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from hkit_data.medallion import (
    EPOCH0,
    _epoch_ms_to_utc,
    _make_record,
    _normalize_iso_utc,
    redact_text,
)

SCHEMA_VERSION = "process-telemetry/1"
DEFAULT_OPENCODE_DB = Path.home() / ".local/share/opencode/opencode.db"
DEFAULT_CLAUDE_DIR = Path.home() / ".claude/projects"
DEFAULT_PI_DIR = Path.home() / ".pi/agent/sessions"
HOOK_EVENTS_REL = Path(".storage") / "harness" / "hook_events.jsonl"

_WRITE_TOOLS = frozenset(
    {
        "write",
        "edit",
        "write_file",
        "edit_file",
        "create_file",
        "notebookedit",
        "notebook_edit",
        "apply_patch",
        "multiedit",
        "str_replace_editor",
    }
)
_TEST_DIRS = frozenset({"test", "tests", "__tests__", "testing", "spec", "specs"})
_TEST_NAME_RE = re.compile(r"(?:_test|\.test|\.spec|_spec)\.[A-Za-z0-9]+$")
_FAILURE_RE = re.compile(r"(?i)\b(?:fail(?:ed|ure|ures)?|non-?zero|exit(?:\s+code)?\s*[1-9]\d*)\b")
_RED_RULE_IDS = frozenset({"HG-POST-RECORDED"})
_SUMMARY_LIMIT = 600
_TEXT_PARTS_LIMIT = 20


def _is_test_path(raw: str) -> bool:
    """True for test/spec paths, using the same shape as the pack test rules."""
    parts = [p.lower() for p in raw.replace("\\", "/").split("/") if p]
    if not parts:
        return False
    if any(p in _TEST_DIRS for p in parts[:-1]):
        return True
    name = parts[-1]
    stem = name.split(".")[0]
    return stem.startswith("test_") or stem == "test" or bool(_TEST_NAME_RE.search(name))


@dataclass(frozen=True)
class _Action:
    order: int
    timestamp: str
    kind: str
    path: str


@dataclass
class _Session:
    session_id: str
    source_type: str = "hook_events"
    agent: str = "unknown"
    model: str = "unknown"
    timestamp_utc: str = EPOCH0
    text_parts: list[str] = field(default_factory=list)
    actions: list[_Action] = field(default_factory=list)
    errors: int = 0
    thrash: int = 0
    denies: int = 0
    rework: int = 0
    corr: int = 0

    def add_text(self, text: Any) -> None:
        if isinstance(text, str) and text.strip() and len(self.text_parts) < _TEXT_PARTS_LIMIT:
            self.text_parts.append(text.strip()[:400])

    @property
    def summary(self) -> str:
        return " | ".join(self.text_parts)[:_SUMMARY_LIMIT]


class _Collector:
    def __init__(self) -> None:
        self.sessions: dict[str, _Session] = {}
        self._order = 0

    def session(self, sid: str) -> _Session:
        return self.sessions.setdefault(sid, _Session(sid))

    def action(self, sid: str, timestamp: Any, kind: str, path: str = "") -> None:
        self._order += 1
        self.session(sid).actions.append(
            _Action(self._order, _normalize_iso_utc(str(timestamp or "")), kind, path)
        )


def _parse_preview(raw: Any) -> dict[str, Any]:
    if isinstance(raw, dict):
        return raw
    if not isinstance(raw, str) or not raw.strip():
        return {}
    try:
        parsed = json.loads(raw)
    except (json.JSONDecodeError, TypeError):
        return {}
    return parsed if isinstance(parsed, dict) else {}


def _is_red_event(event: dict[str, Any]) -> bool:
    rule = str(event.get("rule_id") or "")
    reason = str(event.get("reason") or "")
    return rule in _RED_RULE_IDS or bool(_FAILURE_RE.search(reason))


def _read_hook_events(path: Path, collector: _Collector) -> None:
    if not path.exists():
        return
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        if not line.strip():
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        if not isinstance(event, dict):
            continue
        preview = _parse_preview(event.get("payload_preview"))
        sid = str(preview.get("session_id") or "")
        if not sid:
            continue
        sess = collector.session(sid)
        host = str(event.get("host") or "auto")
        tool = str(preview.get("tool_name") or event.get("tool_name") or "").lower()
        timestamp = event.get("timestamp_utc") or ""
        if sess.timestamp_utc == EPOCH0 and timestamp:
            sess.timestamp_utc = _normalize_iso_utc(str(timestamp))
        if sess.agent == "unknown":
            sess.agent = host
        if tool in _WRITE_TOOLS and str(event.get("phase") or "").lower() != "post":
            target = preview.get("path") or event.get("target_path")
            if isinstance(target, str) and target:
                collector.action(sid, timestamp, "write", target)
        for key in ("redacted_cmd", "command"):
            sess.add_text(preview.get(key))
        if _is_red_event(event):
            sess.errors += 1
            collector.action(sid, timestamp, "red")
        if str(event.get("decision") or "") == "deny":
            sess.denies += 1


def _message_timestamp(payload: dict[str, Any], fallback: str) -> str:
    for key in ("timestamp", "time", "created_at"):
        if payload.get(key):
            return str(payload[key])
    return fallback


def _read_opencode(
    db: Path, collector: _Collector, project_filter: str | None, all_projects: bool
) -> None:
    if not db.exists():
        return
    session_sql = (
        "SELECT id, directory, title, agent, model, time_created, idle_outcome, "
        "resume_attempts FROM session_v2"
    )
    message_sql = (
        "SELECT m.session_id, m.seq, m.data FROM session_message m "
        "JOIN session_v2 s ON s.id = m.session_id"
    )
    params: list[str] = []
    if not all_projects and project_filter:
        session_sql += " WHERE lower(directory) LIKE ?"
        message_sql += " WHERE lower(s.directory) LIKE ?"
        params = [f"%{project_filter.lower()}%"]
    conn = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
    conn.row_factory = sqlite3.Row
    try:
        sessions = conn.execute(session_sql + " ORDER BY id", params).fetchall()
        rows = conn.execute(message_sql + " ORDER BY m.session_id, m.seq", params).fetchall()
    finally:
        conn.close()
    by_session: dict[str, list[str]] = {}
    for row in rows:
        by_session.setdefault(str(row["session_id"]), []).append(str(row["data"]))

    for record in sessions:
        sid = str(record["id"])
        sess = collector.session(sid)
        sess.source_type = "opencode_session"
        sess.agent = str(record["agent"] or "opencode")
        sess.model = str(record["model"] or "unknown")
        start = _epoch_ms_to_utc(record["time_created"])
        sess.timestamp_utc = start
        sess.add_text(record["title"])
        if record["idle_outcome"] == "failed":
            sess.errors += 1
            collector.action(sid, start, "red")
        sess.thrash += int(record["resume_attempts"] or 0)
        for raw in by_session.get(sid, []):
            try:
                payload = json.loads(raw)
            except (json.JSONDecodeError, TypeError):
                continue
            if not isinstance(payload, dict):
                continue
            timestamp = _message_timestamp(payload, start)
            if payload.get("finish") == "error" or payload.get("error"):
                sess.errors += 1
                collector.action(sid, timestamp, "red")
            for item in payload.get("content") or []:
                if not isinstance(item, dict):
                    continue
                if item.get("type") != "tool":
                    continue
                tool = str(item.get("name") or "").lower()
                state = item.get("state") if isinstance(item.get("state"), dict) else {}
                inp = state.get("input") if isinstance(state.get("input"), dict) else {}
                target = inp.get("filePath") or inp.get("path")
                if tool in _WRITE_TOOLS and isinstance(target, str) and target:
                    collector.action(sid, timestamp, "write", target)
                meta = state.get("metadata") if isinstance(state.get("metadata"), dict) else {}
                exit_code = meta.get("exit")
                if (
                    state.get("status") == "error"
                    or state.get("error")
                    or (isinstance(exit_code, int) and exit_code != 0)
                ):
                    sess.errors += 1
                    collector.action(sid, timestamp, "red")


def _read_claude(
    claude_dir: Path, collector: _Collector, project_filter: str | None, all_projects: bool
) -> None:
    if not claude_dir.exists():
        return
    glob = "*" if (all_projects or not project_filter) else f"*{project_filter}*"
    files = [
        path
        for project in sorted(claude_dir.glob(glob))
        if project.is_dir()
        for path in sorted(project.glob("*.jsonl"))
    ]
    for fpath in files:
        sid = fpath.stem
        sess = collector.session(sid)
        sess.source_type = "claude_session"
        sess.agent = "claude"
        sess.model = "claude"
        for line in fpath.read_text(encoding="utf-8", errors="replace").splitlines():
            if not line.strip():
                continue
            try:
                entry = json.loads(line)
            except json.JSONDecodeError:
                continue
            if not isinstance(entry, dict):
                continue
            timestamp = str(entry.get("timestamp") or "")
            if sess.timestamp_utc == EPOCH0 and timestamp:
                sess.timestamp_utc = _normalize_iso_utc(timestamp)
            message = entry.get("message")
            if not isinstance(message, dict):
                continue
            if message.get("model"):
                sess.model = str(message["model"])
            content = message.get("content")
            if isinstance(content, str):
                sess.add_text(content)
            elif isinstance(content, list):
                for item in content:
                    if not isinstance(item, dict):
                        continue
                    if item.get("type") == "text":
                        sess.add_text(item.get("text"))
                    elif item.get("type") == "tool_use":
                        tool = str(item.get("name") or "").lower()
                        args = item.get("input") if isinstance(item.get("input"), dict) else {}
                        target = args.get("file_path") or args.get("path")
                        if tool in _WRITE_TOOLS and isinstance(target, str) and target:
                            collector.action(sid, timestamp, "write", target)
                    elif item.get("type") == "tool_result" and item.get("is_error"):
                        sess.errors += 1
                        collector.action(sid, timestamp, "red")
                        sess.add_text(item.get("content"))


def _read_pi(
    pi_dir: Path, collector: _Collector, project_filter: str | None, all_projects: bool
) -> None:
    if not pi_dir.exists():
        return
    for fpath in sorted(pi_dir.rglob("*.jsonl")):
        raw_text = fpath.read_text(encoding="utf-8", errors="replace")
        scope = f"{fpath.parent.name}\n{raw_text}"
        if not all_projects and project_filter and project_filter.lower() not in scope.lower():
            continue
        entries: list[dict[str, Any]] = []
        for line in raw_text.splitlines():
            if not line.strip():
                continue
            try:
                entry = json.loads(line)
            except json.JSONDecodeError:
                continue
            if isinstance(entry, dict):
                entries.append(entry)
        sid = next(
            (str(e.get("id")) for e in entries if e.get("type") == "session" and e.get("id")),
            fpath.stem,
        )
        sess = collector.session(sid)
        sess.source_type = "pi_session"
        sess.agent = "pi"
        sess.model = "pi"
        for entry in entries:
            timestamp = str(entry.get("timestamp") or "")
            if sess.timestamp_utc == EPOCH0 and timestamp:
                sess.timestamp_utc = _normalize_iso_utc(timestamp)
            etype = entry.get("type")
            if etype == "model_change" and entry.get("modelId"):
                sess.model = str(entry.get("modelId"))
            if etype != "message" or not isinstance(entry.get("message"), dict):
                continue
            message = entry["message"]
            if message.get("model"):
                sess.model = str(message["model"])
            content = message.get("content")
            if isinstance(content, str):
                sess.add_text(content)
            elif isinstance(content, list):
                for item in content:
                    if not isinstance(item, dict):
                        continue
                    if item.get("text"):
                        sess.add_text(item["text"])
                    if item.get("type") != "toolCall":
                        continue
                    tool = str(item.get("name") or "").lower()
                    args = item.get("arguments") if isinstance(item.get("arguments"), dict) else {}
                    target = args.get("path") or args.get("file_path") or args.get("filename")
                    if tool in _WRITE_TOOLS and isinstance(target, str) and target:
                        collector.action(sid, timestamp, "write", target)
            if message.get("isError") or str(message.get("stopReason") or "") in (
                "error",
                "aborted",
            ):
                sess.errors += 1
                collector.action(sid, timestamp, "red")
            if message.get("errorMessage"):
                sess.errors += 1
                sess.add_text(message["errorMessage"])


def _finalize(sess: _Session) -> dict[str, Any]:
    actions = sorted(sess.actions, key=lambda a: (a.timestamp, a.order))
    test_pos = [i for i, a in enumerate(actions) if a.kind == "write" and _is_test_path(a.path)]
    impl_pos = [i for i, a in enumerate(actions) if a.kind == "write" and not _is_test_path(a.path)]
    red_pos = [i for i, a in enumerate(actions) if a.kind == "red"]
    first_test = min(test_pos) if test_pos else None
    first_impl = min(impl_pos) if impl_pos else None
    first_red = min(red_pos) if red_pos else None
    if first_test is None and first_impl is None:
        test_first: bool | None = None
    elif first_test is not None and (first_impl is None or first_test < first_impl):
        test_first = True
    else:
        test_first = False
    pain = _make_record(
        f"{sess.source_type}:{sess.session_id}",
        sess.source_type,
        sess.session_id,
        sess.timestamp_utc,
        sess.agent,
        sess.model,
        sess.session_id,
        sess.summary,
        error_count=sess.errors,
        thrash_count=sess.thrash,
        deny_count=sess.denies,
        rework_count=sess.rework,
        user_correction_count=sess.corr,
    ).pain_score
    summary, _ = redact_text(sess.summary)
    return {
        "session_id": sess.session_id,
        "source_type": sess.source_type,
        "agent": sess.agent,
        "model": sess.model,
        "timestamp_utc": sess.timestamp_utc,
        "pain_score": pain,
        "test_files_written": len(test_pos),
        "impl_files_written": len(impl_pos),
        "test_first": test_first,
        "red_observed": bool(red_pos) or sess.errors > 0,
        "red_before_green": bool(
            first_red is not None and first_impl is not None and first_red < first_impl
        ),
        "redacted_summary": summary,
    }


def collect_process_telemetry(
    repo: Path | str | None = None,
    *,
    opencode_db: Path | str | None = None,
    claude_dir: Path | str | None = None,
    pi_dir: Path | str | None = None,
    hook_events: Path | str | None = None,
    project_filter: str | None = None,
    all_projects: bool = False,
) -> dict[str, Any]:
    """Collect one passive telemetry record per session from read-only sources."""
    root = Path(repo) if repo is not None else Path.cwd()
    collector = _Collector()
    _read_hook_events(
        Path(hook_events) if hook_events is not None else root / HOOK_EVENTS_REL, collector
    )
    _read_opencode(
        Path(opencode_db) if opencode_db is not None else DEFAULT_OPENCODE_DB,
        collector,
        project_filter,
        all_projects,
    )
    _read_claude(
        Path(claude_dir) if claude_dir is not None else DEFAULT_CLAUDE_DIR,
        collector,
        project_filter,
        all_projects,
    )
    _read_pi(
        Path(pi_dir) if pi_dir is not None else DEFAULT_PI_DIR,
        collector,
        project_filter,
        all_projects,
    )
    sessions = [
        _finalize(s)
        for s in sorted(collector.sessions.values(), key=lambda s: (s.timestamp_utc, s.session_id))
    ]
    return {
        "schema_version": SCHEMA_VERSION,
        "sessions": sessions,
        "session_count": len(sessions),
        "pain_score_zero_count": sum(1 for s in sessions if s["pain_score"] == 0),
        "test_first_count": sum(1 for s in sessions if s["test_first"] is True),
        "red_observed_count": sum(1 for s in sessions if s["red_observed"]),
    }


def _redact_payload(value: Any) -> Any:
    if isinstance(value, str):
        return redact_text(value)[0]
    if isinstance(value, list):
        return [_redact_payload(item) for item in value]
    if isinstance(value, dict):
        return {key: _redact_payload(item) for key, item in value.items()}
    return value


def write_process_telemetry(
    output_path: Path | str,
    repo: Path | str | None = None,
    *,
    opencode_db: Path | str | None = None,
    claude_dir: Path | str | None = None,
    pi_dir: Path | str | None = None,
    hook_events: Path | str | None = None,
    project_filter: str | None = None,
    all_projects: bool = False,
) -> Path:
    """Write the redacted session projection as JSON and return its path."""
    payload = _redact_payload(
        collect_process_telemetry(
            repo,
            opencode_db=opencode_db,
            claude_dir=claude_dir,
            pi_dir=pi_dir,
            hook_events=hook_events,
            project_filter=project_filter,
            all_projects=all_projects,
        )
    )
    dest = Path(output_path)
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    return dest


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Collect passive process-fidelity telemetry.")
    parser.add_argument("--repo", default=".")
    parser.add_argument("--out", default=None)
    parser.add_argument("--opencode-db", default=None)
    parser.add_argument("--claude-dir", default=None)
    parser.add_argument("--pi-dir", default=None)
    parser.add_argument("--hook-events", default=None)
    parser.add_argument("--project-filter", default=None)
    parser.add_argument("--all-projects", action="store_true")
    args = parser.parse_args(argv)
    kwargs = dict(
        opencode_db=args.opencode_db,
        claude_dir=args.claude_dir,
        pi_dir=args.pi_dir,
        hook_events=args.hook_events,
        project_filter=args.project_filter,
        all_projects=args.all_projects,
    )
    if args.out:
        dest = write_process_telemetry(Path(args.out), Path(args.repo), **kwargs)
        print(dest)
    else:
        json.dump(collect_process_telemetry(Path(args.repo), **kwargs), sys.stdout, indent=2)
        sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
