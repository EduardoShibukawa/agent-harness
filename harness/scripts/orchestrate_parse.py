#!/usr/bin/env python3
# ruff: noqa: F821
"""Official Wave Orchestration protocol CLI (`GOV-004 §3`, `GOV-003 §5`).

Deterministic, stdlib-only helper for supervised Orca wave orchestration:

  validate-plan   Structural + disjoint-ownership + cross-model validator gate for a Wave Plan JSON.
  check-diff      Ownership boundary check for a worker's changed files (git or explicit `--files`).
  check-quotas    Quota-aware routing recommendation from `orca account list --json`.
  render-brief    Render a self-contained Markdown brief for one worker/validator.

Exit codes: 0 success, 1 a gate failed, 2 usage/config error.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

VALID_ROLES = ("implementer", "integrator", "validator", "merger")
READ_ONLY_ROLES = ("validator", "merger")

# `data/` is read-only for every actor (`ATR-D01`); the rest are never safe to "own".
FORBIDDEN_PATHS = ("data/", ".git/", ".env", ".storage/")
FORBIDDEN_FRAGMENTS = ("data/", ".git/", ".env", ".storage/")

GLOB_CHARS = ("*", "?", "[")

PRIMARY_AGENT = "opencode"
PRIMARY_MODEL = "cent-ai/deepseek-v4.1-flash-free"
PRIMARY_COST = "$0"
PRIMARY_INVARIANTS = (
    "`orca worktree create` MUST run BEFORE "
    "`orca orchestration worker-start --worktree <id> --agent opencode "
    f"--model {PRIMARY_MODEL}`",
    "`--effort` is unsupported for the opencode worker-start path — omit it.",
    "`opencode2` does not accept launch-time `--model`; it runs from its own config file.",
)

VALIDATOR_PREFERENCE = ("antigravity", "claude", "codex")


# --------------------------------------------------------------------------------------
# Path / glob ownership algebra
# --------------------------------------------------------------------------------------
def normalize_pattern(pattern: str) -> str:
    """Normalise an ownership path or glob: POSIX separators, no `./`, no trailing slash."""
    value = pattern.strip().replace("\\", "/")
    while value.startswith("./"):
        value = value[2:]
    return value.rstrip("/")


def is_glob(pattern: str) -> bool:
    return any(char in pattern for char in GLOB_CHARS)


def static_prefix(pattern: str) -> str:
    """The literal path components before the first glob component."""
    parts: list[str] = []
    for part in pattern.split("/"):
        if any(char in part for char in GLOB_CHARS):
            break
        parts.append(part)
    return "/".join(parts)


def _parts_compatible(left: str, right: str) -> bool:
    """True when two static prefixes can describe the same subtree (fail-closed)."""
    left_parts = [part for part in left.split("/") if part]
    right_parts = [part for part in right.split("/") if part]
    for left_part, right_part in zip(left_parts, right_parts, strict=False):
        if left_part == right_part:
            continue
        if any(char in left_part or char in right_part for char in GLOB_CHARS):
            continue
        return False
    return True


def _literal_contains(container: str, path: str) -> bool:
    """Path-component containment: `src/copilot` contains `src/copilot/agent.py`."""
    if not container:
        return False
    return path == container or path.startswith(container + "/")


def glob_to_regex(pattern: str) -> re.Pattern[str]:
    """Translate a path glob into an anchored regex (`**` crosses separators)."""
    out: list[str] = []
    index = 0
    length = len(pattern)
    while index < length:
        char = pattern[index]
        if char == "*":
            if pattern[index : index + 2] == "**":
                out.append("(?s:.*)")
                index += 2
            else:
                out.append("[^/]*")
                index += 1
        elif char == "?":
            out.append("[^/]")
            index += 1
        elif char == "[":
            end = pattern.find("]", index + 1)
            if end == -1:
                out.append(re.escape(char))
                index += 1
            else:
                out.append(pattern[index : end + 1])
                index = end + 1
        else:
            out.append(re.escape(char))
            index += 1
    return re.compile("^" + "".join(out) + "$")


def glob_matches(pattern: str, path: str) -> bool:
    return glob_to_regex(normalize_pattern(pattern)).match(normalize_pattern(path)) is not None


def file_matches(pattern: str, path: str) -> bool:
    """Does a changed file fall under an ownership path/glob?"""
    pattern = normalize_pattern(pattern)
    path = normalize_pattern(path)
    if is_glob(pattern):
        return glob_matches(pattern, path)
    return _literal_contains(pattern, path)


def patterns_overlap(left: str, right: str) -> bool:
    """True when two `owns` entries can claim the same path (exact, prefix, or glob)."""
    left = normalize_pattern(left)
    right = normalize_pattern(right)
    if not left or not right:
        return False

    left_glob = is_glob(left)
    right_glob = is_glob(right)

    if not left_glob and not right_glob:
        return _literal_contains(left, right) or _literal_contains(right, left)

    if left_glob and right_glob:
        # Conservative: compatible static prefixes can intersect.
        return _parts_compatible(static_prefix(left), static_prefix(right))

    literal, glob = (right, left) if left_glob else (left, right)
    if glob_matches(glob, literal):
        return True
    glob_prefix = static_prefix(glob)
    return _literal_contains(literal, glob_prefix) or _literal_contains(glob_prefix, literal)


def forbidden_ownership(owns: list[str]) -> list[str]:
    bad: list[str] = []
    for own in owns:
        if any(patterns_overlap(own, forbidden) for forbidden in FORBIDDEN_PATHS):
            bad.append(own)
    return bad


# --------------------------------------------------------------------------------------
# Plan loading / validation
# --------------------------------------------------------------------------------------
def load_json_file(path: str | Path) -> Any:
    try:
        with Path(path).open(encoding="utf-8") as handle:
            return json.load(handle)
    except FileNotFoundError as exc:
        raise SystemExit(f"error: file not found: {path}") from exc
    except json.JSONDecodeError as exc:
        raise SystemExit(f"error: invalid JSON in {path}: {exc}") from exc


def load_plan(path: str | Path) -> dict[str, Any]:
    plan = load_json_file(path)
    if not isinstance(plan, dict):
        raise SystemExit(f"error: plan must be a JSON object, got {type(plan).__name__}")
    return plan


def _iter_workers(plan: dict[str, Any]) -> list[tuple[str, dict[str, Any], dict[str, Any]]]:
    workers: list[tuple[str, dict[str, Any], dict[str, Any]]] = []
    for wave in plan.get("waves", []) or []:
        if not isinstance(wave, dict):
            continue
        wave_id = wave.get("id", "<unknown-wave>")
        for worker in wave.get("workers", []) or []:
            if isinstance(worker, dict):
                workers.append((wave_id, wave, worker))
    return workers


def model_family(agent: str, model: str) -> str:
    text = f"{agent} {model}".lower()
    families = (
        ("gemini", ("gemini",)),
        ("claude", ("claude", "anthropic")),
        ("codex", ("codex", "openai", "gpt-", "o3", "o4")),
        ("deepseek", ("deepseek", "cent-ai")),
    )
    for family, needles in families:
        if any(needle in text for needle in needles):
            return family
    return agent.lower() or "unknown"


def _validate_worker(
    wave_id: str,
    wave: dict[str, Any],
    wave_workers: list[dict[str, Any]],
    worker: dict[str, Any],
    index: int,
    errors: list[str],
) -> None:
    label = worker.get("id") or f"{wave_id}#worker[{index}]"
    where = f"wave {wave_id!r} worker {label!r}"

    role = worker.get("role")
    if not worker.get("id") or not isinstance(worker.get("id"), str):
        errors.append(f"{where}: missing non-empty `id`")
    if role not in VALID_ROLES:
        errors.append(f"{where}: role {role!r} is invalid (expected one of {', '.join(VALID_ROLES)})")
    if not worker.get("agent") or not isinstance(worker.get("agent"), str):
        errors.append(f"{where}: missing non-empty `agent`")

    owns = worker.get("owns")
    if not isinstance(owns, list):
        errors.append(f"{where}: missing `owns` list")
        owns = []
    if role in READ_ONLY_ROLES:
        if any(not isinstance(own, str) or not own.strip() for own in owns):
            errors.append(f"{where}: `owns` entries must be non-empty strings")
    elif not owns:
        errors.append(f"{where}: `owns` must be non-empty for role {role!r}")

    for bad in forbidden_ownership(owns):
        errors.append(
            f"{where}: `owns` includes forbidden path/pattern {bad!r} (ATR-D01 read-only: data/, .git/, .env, .storage/)"
        )

    forbids = worker.get("forbids")
    if not isinstance(forbids, list) or not forbids:
        errors.append(f"{where}: missing non-empty `forbids` list")
        forbids = []
    if role in ("implementer", "integrator"):
        normalised = {normalize_pattern(str(item)) for item in forbids}
        if not any(item in normalised for item in ("data", "**", "data/**", "*")):
            errors.append(f'{where}: `forbids` must include "data/" (ATR-D01 read-only raw data)')

    oracle = worker.get("oracle")
    if not isinstance(oracle, list) or not oracle or any(not isinstance(cmd, str) or not cmd.strip() for cmd in oracle):
        errors.append(f"{where}: missing non-empty `oracle` command list")

    # Parallel-wave disjointness: only same-wave, parallel workers must not overlap.
    parallel = wave.get("parallel")
    if parallel is None:
        parallel = len(wave_workers) > 1
    if parallel:
        for other in wave_workers:
            if other is worker or not isinstance(other, dict):
                continue
            other_owns = other.get("owns") or []
            if not isinstance(other_owns, list):
                continue
            for own in owns:
                for other_own in other_owns:
                    if not isinstance(own, str) or not isinstance(other_own, str):
                        continue
                    if patterns_overlap(own, other_own):
                        errors.append(
                            f"{where}: owns {own!r} overlaps {other.get('id')!r} owns {other_own!r} "
                            f"in parallel {wave_id!r}"
                        )


def validate_plan(plan: dict[str, Any]) -> dict[str, Any]:
    errors: list[str] = []
    warnings: list[str] = []

    name = plan.get("name")
    if not name or not isinstance(name, str):
        errors.append("plan: missing non-empty `name`")
    base_ref = plan.get("base_ref", "main")
    if not isinstance(base_ref, str) or not base_ref.strip():
        errors.append("plan: `base_ref` must be a non-empty string")

    waves = plan.get("waves")
    if not isinstance(waves, list) or not waves:
        errors.append("plan: missing non-empty `waves` list")
        waves = []

    seen_ids: dict[str, str] = {}
    all_workers: list[dict[str, Any]] = []
    wave_ids: list[str] = []

    for wave_index, wave in enumerate(waves):
        if not isinstance(wave, dict):
            errors.append(f"plan: wave[{wave_index}] must be an object")
            continue
        wave_id = wave.get("id")
        if not wave_id or not isinstance(wave_id, str):
            errors.append(f"plan: wave[{wave_index}] missing non-empty `id`")
            wave_id = f"wave[{wave_index}]"
        if wave_id in wave_ids:
            errors.append(f"plan: duplicate wave id {wave_id!r}")
        wave_ids.append(wave_id)

        wave_workers = wave.get("workers")
        if not isinstance(wave_workers, list) or not wave_workers:
            errors.append(f"wave {wave_id!r}: missing non-empty `workers` list")
            continue
        for worker_index, worker in enumerate(wave_workers):
            if not isinstance(worker, dict):
                errors.append(f"wave {wave_id!r}: worker[{worker_index}] must be an object")
                continue
            worker_id = worker.get("id")
            if isinstance(worker_id, str) and worker_id:
                if worker_id in seen_ids:
                    errors.append(
                        f"plan: duplicate worker id {worker_id!r} (waves {seen_ids[worker_id]!r} and {wave_id!r})"
                    )
                else:
                    seen_ids[worker_id] = wave_id
            all_workers.append(worker)
            _validate_worker(wave_id, wave, wave_workers, worker, worker_index, errors)

    implementers = [w for w in all_workers if w.get("role") == "implementer"]
    validators = [w for w in all_workers if w.get("role") == "validator"]

    if implementers and not validators:
        errors.append("plan: implementer workers require at least one `validator` worker")
    for validator in validators:
        for implementer in implementers:
            if validator.get("id") == implementer.get("id"):
                continue  # already reported as a duplicate id
            if validator.get("cross_model"):
                continue  # explicitly documented exception
            validator_family = model_family(str(validator.get("agent", "")), str(validator.get("model", "")))
            implementer_family = model_family(str(implementer.get("agent", "")), str(implementer.get("model", "")))
            if validator.get("agent") == implementer.get("agent") and validator.get("model") == implementer.get(
                "model"
            ):
                errors.append(
                    f"plan: validator {validator.get('id')!r} uses the exact same agent+model as "
                    f"implementer {implementer.get('id')!r} — cross-model independence required"
                )
            elif validator_family == implementer_family:
                errors.append(
                    f"plan: validator {validator.get('id')!r} family {validator_family!r} matches "
                    f"implementer {implementer.get('id')!r} family — use a different model family "
                    f"(antigravity/gemini, claude, or codex) or set `cross_model`"
                )

    if validators and not implementers:
        warnings.append("plan: validator wave without implementer wave — nothing to validate yet")

    summary = {
        "ok": not errors,
        "name": name,
        "base_ref": base_ref,
        "waves": len(waves),
        "workers": len(all_workers),
        "implementers": [w.get("id") for w in implementers],
        "validators": [w.get("id") for w in validators],
        "errors": errors,
        "warnings": warnings,
    }
    return summary


def cmd_validate_plan(args: argparse.Namespace) -> int:
    plan = load_plan(args.plan)
    summary = validate_plan(plan)
    if args.json:
        print(json.dumps(summary, indent=2, sort_keys=True))
    else:
        if summary["ok"]:
            print(
                f"OK: plan {summary['name']!r} — {summary['waves']} wave(s), "
                f"{summary['workers']} worker(s), {len(summary['validators'])} validator(s)"
            )
            for warning in summary["warnings"]:
                print(f"warning: {warning}")
        else:
            print(f"INVALID: plan {summary['name']!r}", file=sys.stderr)
            for error in summary["errors"]:
                print(f"error: {error}", file=sys.stderr)
    return 0 if summary["ok"] else 1


# --------------------------------------------------------------------------------------
# check-diff
# --------------------------------------------------------------------------------------
def _git_changed_files(base_ref: str) -> list[str]:
    # Compare against the merge-base, not the base branch tip. If the base advanced while the worker
    # branch was in flight, `git diff <base>` would also list the base's own commits and false-positive
    # on files this worker never touched. The merge-base is the exact point the worker branched from.
    base = subprocess.run(
        ["git", "merge-base", base_ref, "HEAD"],
        capture_output=True,
        text=True,
        check=False,
    )
    if base.returncode != 0:
        raise SystemExit(f"error: `git merge-base {base_ref} HEAD` failed: {base.stderr.strip()}")
    merge_base = base.stdout.strip()
    changed: set[str] = set()
    diff = subprocess.run(
        ["git", "diff", "--name-only", merge_base],
        capture_output=True,
        text=True,
        check=False,
    )
    if diff.returncode != 0:
        raise SystemExit(f"error: `git diff --name-only {merge_base}` failed: {diff.stderr.strip()}")
    changed.update(line.strip() for line in diff.stdout.splitlines() if line.strip())

    status = subprocess.run(
        ["git", "status", "--porcelain"],
        capture_output=True,
        text=True,
        check=False,
    )
    if status.returncode != 0:
        raise SystemExit(f"error: `git status --porcelain` failed: {status.stderr.strip()}")
    for line in status.stdout.splitlines():
        if not line.strip():
            continue
        entry = line[3:].strip()
        if " -> " in entry:
            entry = entry.split(" -> ", 1)[1]
        if entry:
            changed.add(entry)
    return sorted(changed)


def _find_worker(plan: dict[str, Any], worker_id: str) -> dict[str, Any] | None:
    for _wave_id, _wave, worker in _iter_workers(plan):
        if worker.get("id") == worker_id:
            return worker
    return None


def cmd_check_diff(args: argparse.Namespace) -> int:
    plan = load_plan(args.plan)
    worker = _find_worker(plan, args.worker)
    if worker is None:
        raise SystemExit(f"error: worker {args.worker!r} not found in plan {plan.get('name')!r}")

    if args.files:
        files = [normalize_pattern(path) for path in args.files]
    else:
        base_ref = args.base or plan.get("base_ref") or "main"
        files = _git_changed_files(base_ref)

    owns = [normalize_pattern(str(own)) for own in worker.get("owns") or []]
    forbids = [normalize_pattern(str(item)) for item in worker.get("forbids") or []]
    errors: list[str] = []

    for path in files:
        for forbidden in FORBIDDEN_PATHS:
            if file_matches(forbidden, path):
                errors.append(f"{path}: forbidden path (matches {forbidden!r}, ATR-D01 read-only)")
                break
        else:
            matched = [own for own in owns if file_matches(own, path)]
            if not matched:
                errors.append(f"{path}: outside worker's `owns` {owns!r}")
            for forbid in forbids:
                if file_matches(forbid, path):
                    errors.append(f"{path}: matches worker `forbids` {forbid!r}")

    result = {
        "ok": not errors,
        "plan": plan.get("name"),
        "worker": args.worker,
        "files": files,
        "owns": owns,
        "errors": errors,
    }
    if args.json:
        print(json.dumps(result, indent=2, sort_keys=True))
    else:
        if result["ok"]:
            print(f"OK: {args.worker} changed {len(files)} file(s), all inside `owns`")
        else:
            print(f"BOUNDARY VIOLATION: {args.worker}", file=sys.stderr)
            for error in errors:
                print(f"error: {error}", file=sys.stderr)
    return 0 if result["ok"] else 1
