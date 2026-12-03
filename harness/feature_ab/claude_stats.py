"""SPEC-H41 T03: pure transcript and hook-log statistics for the Claude batch driver (no I/O beyond reading files)."""

from __future__ import annotations

import json
import statistics
from pathlib import Path

from harness.feature_ab import claude_host as ch

FAIL_OPEN = ("gate check skipped", "hook time budget")


def transcript_stats(files: list[Path]) -> dict:
    uses, msg_ids, compactions, fail_open = 0, set(), 0, 0
    for f in files:
        for line in f.read_text(errors="replace").splitlines():
            fail_open += sum(1 for s in FAIL_OPEN if s in line)
            try:
                e = json.loads(line)
            except ValueError:
                continue
            msg = e.get("message") if isinstance(e, dict) else None
            if e.get("subtype") == "compact_boundary":
                compactions += 1
            if e.get("type") == "assistant" and isinstance(msg, dict):
                msg_ids.add(msg.get("id") or e.get("uuid"))
                content = msg.get("content")
                uses += sum(1 for b in content if isinstance(b, dict) and b.get("type") == "tool_use") if content else 0
    return {
        "tool_calls_total": uses,
        "llm_calls": len(msg_ids),
        "compactions": compactions,
        "atlas_fail_open": fail_open,
    }


def hooklog_stats(entries: list[dict]) -> dict:
    cmd = lambda e: (e["stdin"].get("tool_input") or {}).get("command", "")  # noqa: E731
    bash = [e for e in entries if isinstance(e.get("stdin"), dict) and e["stdin"].get("tool_name") == "Bash"]
    pre = [cmd(e) for e in bash if e["event"] == "PreToolUse"]
    post = [cmd(e) for e in bash if e["event"] == "PostToolUse"]
    modes = {e["stdin"].get("permission_mode") for e in entries if isinstance(e.get("stdin"), dict)} - {None}
    start: dict[str, float] = {}
    spans: list[float] = []
    for e in entries:
        tid = e["stdin"].get("tool_use_id") if isinstance(e.get("stdin"), dict) else None
        if tid and e["event"] == "PreToolUse":
            start[tid] = e["t"]
        elif tid and e["event"] == "PostToolUse" and tid in start:
            spans.append(e["t"] - start[tid])
    stats = {"n": len(spans), "mean": round(statistics.fmean(spans), 3), "max": round(max(spans), 3)} if spans else {}
    return {
        "permission_modes": sorted(modes),
        "bash_pre": pre,
        "bash_post": post,
        "rewrites": ch.rewrite_count(post),
        "tool_span_s": stats,
    }
