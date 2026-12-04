"""M10 — post-compaction repeat-read analysis.

Pure helpers that consume a transcript (list of message dicts) and report how
often files are re-read, especially after a compaction boundary, and whether a
later read's range matches an earlier one. Testable with synthetic transcripts.
"""

from __future__ import annotations

from collections import defaultdict
from typing import Any


def _is_compaction(msg: Any) -> bool:
    if not isinstance(msg, dict):
        return False
    if msg.get("type") == "compaction" or msg.get("role") == "compaction":
        return True
    if msg.get("compaction") is True:
        return True
    # OpenCode-style: a message whose content marks a compaction boundary.
    content = msg.get("content")
    if isinstance(content, list):
        for item in content:
            if isinstance(item, dict) and item.get("type") == "compaction":
                return True
    return False


def _read_calls(msg: Any) -> list[tuple[str, int | None, int | None]]:
    """Return (file_path, offset, limit) for every Read in a message."""
    out: list[tuple[str, int | None, int | None]] = []
    if not isinstance(msg, dict):
        return out
    # Direct tool-call shape.
    tool = msg.get("tool") or msg.get("tool_name") or msg.get("name")
    if isinstance(tool, str) and tool.lower() in {"read", "view_file", "read_file"}:
        inp = msg.get("input") or msg.get("tool_input") or msg.get("args") or {}
        if isinstance(inp, dict):
            fp = inp.get("file_path") or inp.get("filePath") or inp.get("path")
            if isinstance(fp, str) and fp:
                off = inp.get("offset") or inp.get("start_line") or inp.get("StartLine")
                lim = inp.get("limit") or inp.get("end_line") or inp.get("EndLine")
                out.append((fp, _to_int(off), _to_int(lim)))
    # Content-block shape (Anthropic/OpenCode).
    content = msg.get("content")
    if isinstance(content, list):
        for item in content:
            if not isinstance(item, dict):
                continue
            if item.get("type") not in {"tool_use", "tool"}:
                continue
            name = str(item.get("name") or item.get("tool") or "").lower()
            if name not in {"read", "view_file", "read_file"}:
                continue
            inp = item.get("input") or item.get("args") or {}
            if not isinstance(inp, dict):
                continue
            fp = inp.get("file_path") or inp.get("filePath") or inp.get("path")
            if not isinstance(fp, str) or not fp:
                continue
            off = inp.get("offset") or inp.get("start_line") or inp.get("StartLine")
            lim = inp.get("limit") or inp.get("end_line") or inp.get("EndLine")
            out.append((fp, _to_int(off), _to_int(lim)))
    # OpenCode state shape.
    state = msg.get("state")
    if isinstance(state, dict):
        inp = state.get("input")
        if isinstance(inp, dict):
            name = str(state.get("tool") or msg.get("tool") or "").lower()
            if name in {"read", "view_file", "read_file"}:
                fp = inp.get("file_path") or inp.get("filePath") or inp.get("path")
                if isinstance(fp, str) and fp:
                    off = inp.get("offset") or inp.get("start_line")
                    lim = inp.get("limit") or inp.get("end_line")
                    out.append((fp, _to_int(off), _to_int(lim)))
    return out


def _to_int(value: Any) -> int | None:
    if value is None:
        return None
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        return value
    if isinstance(value, str):
        s = value.strip()
        if s.isdigit():
            return int(s)
    return None


def analyze_repeats(transcript: list[Any]) -> dict[str, Any]:
    """Analyze a transcript for repeat reads, especially post-compaction.

    Returns a dict with aggregate metrics and per-file details.
    """
    total_reads = 0
    files: dict[str, list[tuple[int | None, int | None, int]]] = defaultdict(list)
    # Each entry: (offset, limit, read_index) where read_index increments per read.
    compaction_count = 0
    post_compaction_reads = 0
    seen_compaction = False
    read_index = 0
    for msg in transcript or []:
        if _is_compaction(msg):
            compaction_count += 1
            seen_compaction = True
            continue
        calls = _read_calls(msg)
        for fp, off, lim in calls:
            total_reads += 1
            read_index += 1
            if seen_compaction:
                post_compaction_reads += 1
            files[fp].append((off, lim, read_index))
    # Compute repeats and range matches.
    repeats = 0
    post_compaction_repeats = 0
    range_matches = 0
    # Track read indices that occur after a compaction per file.
    # Determine which read indices are post-compaction by re-walking.
    post_indices: set[int] = set()
    seen = False
    idx = 0
    for msg in transcript or []:
        if _is_compaction(msg):
            seen = True
            continue
        for _ in _read_calls(msg):
            idx += 1
            if seen:
                post_indices.add(idx)
    for _fp, entries in files.items():
        # repeats: any read after the first for that file
        if len(entries) > 1:
            repeats += len(entries) - 1
        # post-compaction repeats: entries that are repeats AND post-compaction
        for i, (off, lim, ri) in enumerate(entries):
            if i == 0:
                continue
            if ri in post_indices:
                post_compaction_repeats += 1
            # range match: same offset+limit as any earlier read of same file
            for poff, plim, _ in entries[:i]:
                if poff == off and plim == lim:
                    range_matches += 1
                    break
    per_file = []
    for fp, entries in sorted(files.items()):
        per_file.append(
            {
                "file": fp,
                "reads": len(entries),
                "repeats": max(0, len(entries) - 1),
                "post_compaction_reads": sum(1 for (_, _, ri) in entries if ri in post_indices),
            }
        )
    return {
        "total_reads": total_reads,
        "unique_files": len(files),
        "repeats": repeats,
        "compactions": compaction_count,
        "post_compaction_reads": post_compaction_reads,
        "post_compaction_repeats": post_compaction_repeats,
        "range_matches": range_matches,
        "files": per_file,
    }


def main(argv: list[str] | None = None) -> int:
    import argparse
    import json as _json
    import sys
    from pathlib import Path

    ap = argparse.ArgumentParser(
        description="Analyze post-compaction repeat reads in a transcript."
    )
    ap.add_argument(
        "transcript", type=Path, help="JSON file: list of messages or {messages: [...]}."
    )
    ap.add_argument("--out", type=Path, default=None)
    ap.add_argument(
        "--repeats",
        action="store_true",
        help="Print only files repeated after a compaction, sorted by repeat count.",
    )
    ap.add_argument("--top", type=int, default=20, help="Max rows with --repeats.")
    args = ap.parse_args(argv)
    raw = _json.loads(args.transcript.read_text(encoding="utf-8"))
    transcript = raw.get("messages") if isinstance(raw, dict) else raw
    if not isinstance(transcript, list):
        print("transcript must be a list", file=sys.stderr)
        return 2
    result = analyze_repeats(transcript)
    if args.repeats:
        rows = [f for f in result["files"] if f["repeats"] > 0]
        rows.sort(key=lambda f: (-f["repeats"], f["file"]))
        rows = rows[: args.top]
        text = _json.dumps(rows, indent=2, sort_keys=True)
    else:
        text = _json.dumps(result, indent=2, sort_keys=True)
    if args.out is not None:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text + "\n", encoding="utf-8")
    else:
        print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
