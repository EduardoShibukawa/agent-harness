"""Ledger local simples de runs (memória). Sem segredos, append-only JSONL."""

from __future__ import annotations

import hashlib
import json
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from .redaction import redact_json

DEFAULT_MEMORY = ".storage/gauntlet/memory.jsonl"


def memory_path(run_dir: str | Path, explicit: str | Path | None = None) -> Path:
    if explicit:
        return Path(explicit)
    # run_dir is a runs collection; keep memory outside it to avoid polluting run listings.
    rd = Path(run_dir)
    if rd.name == "runs" or rd.name.endswith("runs"):
        return rd.parent / "memory.jsonl"
    return rd / "memory.jsonl"


def task_hash(task: str) -> str:
    return hashlib.sha256(task.strip().encode("utf-8")).hexdigest()[:16]


def record_run(
    *,
    run_dir: str | Path,
    memory_file: str | Path | None,
    config: Any,
    decision: dict[str, Any],
    self_eval: dict[str, Any] | None,
    spent_usd: float,
) -> Path:
    path = memory_path(run_dir, memory_file)
    path.parent.mkdir(parents=True, exist_ok=True)
    review = decision.get("review") or {}
    entry = {
        "ts": datetime.now(UTC).isoformat(),
        "run_id": decision.get("run_id"),
        "task_hash": task_hash(getattr(config, "task", "")),
        "task_title": str(getattr(config, "task", "")).strip().splitlines()[0][:120],
        "mode": getattr(config, "mode", None) or decision.get("mode"),
        "outcome": decision.get("outcome"),
        "reason_code": decision.get("reason_code"),
        "rounds": decision.get("round"),
        "review_concerns": review.get("concerns", 0),
        "review_blocked": len(review.get("blocked_by", [])),
        "spent_usd": round(float(spent_usd), 6),
        "self_eval_score": (self_eval or {}).get("score"),
    }
    safe = redact_json(entry)
    with path.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps(safe, ensure_ascii=False) + "\n")
    return path


def read_memory(path: str | Path) -> list[dict[str, Any]]:
    p = Path(path)
    if not p.exists():
        return []
    entries: list[dict[str, Any]] = []
    for line in p.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            obj = json.loads(line)
        except ValueError:
            continue
        if isinstance(obj, dict):
            entries.append(obj)
    return entries


def aggregate(entries: list[dict[str, Any]]) -> dict[str, Any]:
    total = len(entries)
    outcomes: dict[str, int] = {}
    reasons: dict[str, int] = {}
    modes: dict[str, int] = {}
    passed = 0
    for e in entries:
        outcome = str(e.get("outcome") or "UNKNOWN")
        reason = str(e.get("reason_code") or "UNKNOWN")
        mode = str(e.get("mode") or "unknown")
        outcomes[outcome] = outcomes.get(outcome, 0) + 1
        reasons[reason] = reasons.get(reason, 0) + 1
        modes[mode] = modes.get(mode, 0) + 1
        if outcome == "PASS":
            passed += 1
    return {
        "total_runs": total,
        "pass_rate": round(passed / total, 4) if total else 0.0,
        "outcomes": dict(sorted(outcomes.items())),
        "reasons": dict(sorted(reasons.items(), key=lambda kv: (-kv[1], kv[0]))),
        "modes": dict(sorted(modes.items())),
    }
