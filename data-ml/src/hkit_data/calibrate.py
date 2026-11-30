"""SPEC-H04 / ARQ-H01 — periodic calibration: daily-mine, weekly-calibrate, landing.

Opt-in, fail-closed, offline by default; all writes under ``.storage/`` and all
outward effects injected so tests need no shell or sockets.
"""

from __future__ import annotations

import argparse
import contextlib
import json
import os
import subprocess
import sys
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

import yaml
from jsonschema import Draft202012Validator

from hkit_data import recursion, surface
from hkit_data.evidence import assert_no_protected_paths
from hkit_data.library import Library
from hkit_data.medallion import redact_text
from hkit_data.surface import SurfaceSpec
from hkit_data.verify_common import load_schema

CONFIG_REL = Path(".hkit") / "harness2.yaml"
QUEUE_REL = Path(".storage") / "harness" / "weekly_queue.json"
REPORTS_REL = Path(".storage") / "harness" / "reports"
STAGING_REL = Path(".storage") / "harness" / "staging"
JUDGE_REL = Path(".storage") / "judge"
SCHEMA = "harness2_config.schema.json"
LANDING_MODES = ("report_only", "staging_branch", "draft_pr")
AUTO_APPROVE_ENV = ("HKIT_AUTO_APPROVE", "HIKIT_AUTO_APPROVE")
JUDGE_ARGV = ("uv", "run", "--project", "data-ml", "hkit-judge", "pr", "--repo")
SUBCOMMANDS = ("daily-mine", "weekly-calibrate")
GIT_TIMEOUT = 60


class ConfigError(Exception):
    """Invalid or unreadable periodic-calibration configuration."""


@dataclass(frozen=True)
class CalibrationConfig:
    """Validated, normalized view of the opt-in calibration settings."""

    repo: Path
    base: Any
    raw: dict[str, Any]
    daily_mine: bool
    weekly_calibrate: bool
    landing_mode: str
    library_enabled: bool
    library_inject: bool
    library_add_entry: bool


def auto_approve_ignored(env: Mapping[str, str] | None = None) -> list[str]:
    """Return set auto-approve variables (reported, never honored)."""
    source = os.environ if env is None else env
    return [name for name in AUTO_APPROVE_ENV if str(source.get(name, "")).strip()]


def _job_enabled(raw: Mapping[str, Any], key: str) -> bool:
    """Normalize a short (bool) or nested ({'enabled': bool}) job form."""
    value = raw.get(key)
    if isinstance(value, bool):
        return value
    if isinstance(value, Mapping):
        return bool(value.get("enabled", True))
    return False


def _scope_is_by_project(value: Any) -> bool:
    """Accept both ``by_project`` and ``['by_project']`` scope forms."""
    if value == "by_project":
        return True
    if isinstance(value, Sequence) and not isinstance(value, (str, bytes)):
        return "by_project" in value
    return False


def load_calibration_config(repo: str | Path, *, path=None, env=None) -> CalibrationConfig | None:
    """Return validated config or ``None`` when absent/disabled; fail closed otherwise."""
    root = Path(repo)
    config_path = Path(path) if path is not None else root / CONFIG_REL
    if not config_path.is_file():
        return None
    try:
        parsed = yaml.safe_load(config_path.read_text(encoding="utf-8"))
        if not isinstance(parsed, dict):
            raise ConfigError("harness2 config must be a YAML mapping")
        Draft202012Validator(load_schema(SCHEMA)).validate(parsed)
        base = recursion.worktree_probe.validate_config(parsed)
    except ConfigError:
        raise
    except Exception as exc:  # yaml/jsonschema errors -> fail closed
        raise ConfigError(f"invalid harness2 config: {getattr(exc, 'message', exc)}") from exc
    schedule = parsed.get("schedule") or {}
    library = parsed.get("library") or {}
    landing = parsed.get("landing") or {}
    daily = _job_enabled(schedule, "daily_mine")
    weekly = _job_enabled(schedule, "weekly_calibrate")
    if not base.enabled or (not daily and not weekly):
        return None
    mode = landing.get("mode", "report_only") if isinstance(landing, Mapping) else "report_only"
    if mode not in LANDING_MODES:
        raise ConfigError(f"unsupported landing.mode: {mode!r}")
    scope_ok = _scope_is_by_project(library.get("scope", "by_project"))
    lib_enabled = bool(library.get("enabled", False)) and scope_ok
    return CalibrationConfig(
        root,
        base,
        parsed,
        daily,
        weekly,
        mode,
        lib_enabled,
        bool(library.get("inject_in_propose", False)),
        bool(library.get("add_entry", False)),
    )


def _disabled() -> dict[str, Any]:
    return {"status": "disabled", "spent_usd": 0.0, "active_tokens": 0}


def _emit(payload: dict[str, Any]) -> None:
    print(json.dumps(payload, sort_keys=True))


def _run_default(args: Sequence[str], *, cwd=None) -> Any:
    """Outward-effect runner; injectable in every entry point."""
    return subprocess.run(
        list(args),
        cwd=str(cwd) if cwd else None,
        capture_output=True,
        text=True,
        timeout=GIT_TIMEOUT,
        check=False,
    )


def _stamp(date: str | None = None, *, now_fn: Callable[[], datetime] | None = None) -> str:
    if date:
        if len(date) != 8 or not date.isdigit():
            raise ConfigError(f"invalid --date: {date!r} (expected YYYYMMDD)")
        return date
    now = now_fn() if now_fn is not None else datetime.now(UTC)
    return now.strftime("%Y%m%d")


def render_evidence_markdown(evidence: Mapping[str, Any]) -> str:
    """Render a redacted, protected-path-checked inline evidence table."""
    base = evidence.get("base_verify") or {}
    composed = evidence.get("composed_verify") or {}
    otlp = evidence.get("otlp") or {}
    ledger = evidence.get("ledger") or {}
    a, b = otlp.get("base_active_tokens", 0), otlp.get("composed_active_tokens", 0)

    def safe(value: Any) -> str:
        cleaned, _ = redact_text(str(value).replace("\n", " "))
        try:
            assert_no_protected_paths(cleaned)
        except ValueError as exc:
            raise ConfigError(str(exc)) from exc
        return cleaned

    rows: list[tuple[str, Any]] = [
        ("case_id", evidence.get("case_id", "")),
        ("base_verify", base.get("status", "")),
        ("base_counts", json.dumps(base.get("counts", {}), sort_keys=True)),
        ("composed_verify", composed.get("status", "")),
        ("composed_counts", json.dumps(composed.get("counts", {}), sort_keys=True)),
        ("base_active_tokens", a),
        ("composed_active_tokens", b),
        ("active_tokens_delta", int(b or 0) - int(a or 0)),
        ("base_loop_warned", bool(otlp.get("base_loop_warned", False))),
        ("composed_loop_warned", bool(otlp.get("composed_loop_warned", False))),
        ("cue", evidence.get("cue", "")),
        ("lesson", evidence.get("lesson", "")),
        ("ledger_active_tokens", ledger.get("active_tokens", 0)),
        ("ledger_usd", ledger.get("usd", 0.0)),
        ("auto_approve", evidence.get("auto_approve_note", "never auto-approved")),
    ]
    lines = ["# Weekly calibration evidence", "", "| field | value |", "| --- | --- |"]
    lines += [f"| {label} | {safe(value)} |" for label, value in rows]
    diff = str(evidence.get("harness_diff", "")).strip()
    if diff:
        lines += ["", "## harness.diff", "", "```diff", safe(diff), "```"]
    return "\n".join(lines) + "\n"


def _atomic_write(path: Path, text: str) -> None:
    """Write under ``.storage/`` atomically via a same-directory temp file."""
    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_name(path.name + f".tmp-{os.getpid()}")
    try:
        temp.write_text(text, encoding="utf-8")
        temp.replace(path)
    finally:
        if temp.exists():
            temp.unlink()


def _read_judge_payloads(repo: Path) -> tuple[list[dict[str, Any]], int]:
    """Read ``.storage/judge/*.json``; skip malformed JSON with a warning count."""
    root = repo / JUDGE_REL
    payloads: list[dict[str, Any]] = []
    malformed = 0
    if not root.is_dir():
        return payloads, malformed
    for path in sorted(root.glob("*.json")):
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError, json.JSONDecodeError):
            malformed += 1
            continue
        if isinstance(data, dict):
            payloads.append(data)
    return payloads, malformed


def _pain_from_scorecard(payload: Mapping[str, Any]) -> float:
    """Convert a judge scorecard to a higher-is-worse pain score."""
    try:
        score = float(payload.get("effective_score", 100.0))
    except (TypeError, ValueError):
        score = 100.0
    return round(max(0.0, 100.0 - score), 6)


def daily_mine(
    repo: str | Path,
    *,
    config=None,
    gold=None,
    date=None,
    top_n=None,
    read_payloads=None,
    rank_cases=None,
) -> dict[str, Any]:
    """Rank pain cases into ``<repo>/.storage/harness/weekly_queue.json``."""
    root = Path(repo)
    cfg = config or load_calibration_config(root)
    if cfg is None or not cfg.daily_mine:
        return _disabled()
    payloads, malformed = (read_payloads or _read_judge_payloads)(root)
    ranker = rank_cases or recursion.select_pain_cases
    limit = top_n or max(1, cfg.base.max_cases_per_cycle)
    use_gold = gold is not None and Path(gold).is_file()
    source = {"gold": gold, "cases": []} if use_gold else {"cases": []}
    cases = ranker(top_n=limit, **source)
    cases += [
        {
            "case_id": str(p.get("git_sha") or p.get("run_id") or "judge"),
            "input": str(p.get("verdict", "")),
            "pain_score": _pain_from_scorecard(p),
            "source": "judge",
        }
        for p in payloads
    ]
    cleaned: list[dict[str, Any]] = []
    for case in cases:
        item = {
            "case_id": str(case.get("case_id", "")),
            "input": redact_text(str(case.get("input", "")))[0],
            "pain_score": float(case.get("pain_score", 0.0) or 0.0),
            "source": str(case.get("source", "gold")),
        }
        try:
            assert_no_protected_paths(item)
        except ValueError as exc:
            raise ConfigError(str(exc)) from exc
        cleaned.append(item)
    cleaned.sort(key=lambda c: (-c["pain_score"], c["case_id"]))
    queue = {"schema_version": "weekly_queue/1", "generated_on": _stamp(date), "cases": cleaned}
    target = root / QUEUE_REL
    _atomic_write(target, json.dumps(queue, indent=2, sort_keys=True) + "\n")
    return {
        "status": "completed",
        "queued": len(cleaned),
        "malformed_skipped": malformed,
        "queue": str(QUEUE_REL),
        "path": str(target),
    }


def _verify_command(repo: Path) -> list[str]:
    return ["hkit", "verify", "--ratchet", "--layer", "all", "--repo", str(repo)]


def _git(args: Sequence[str], cwd: Path, runner: Callable[..., Any]) -> str:
    done = runner(["git", *args], cwd=cwd)
    out = (getattr(done, "stdout", "") or "").strip()
    if getattr(done, "returncode", 1) != 0:
        raise ConfigError(f"git {' '.join(args)} failed: {out[:300]}")
    return out


def _landable_surface_tree(evidence: Mapping[str, Any]) -> dict[str, str]:
    """Scope a composed surface tree to landable project skills, failing closed.

    Other surfaces (templates, routing patch, agent skills) travel via the
    ``harness.diff`` patch, so only ``.hkit/**`` paths are landable here. Any
    invalid ``.hkit`` path is rejected by the canonical surface validator.
    """
    raw = evidence.get("surface_tree")
    if not raw:
        return {}
    if not isinstance(raw, Mapping):
        raise ConfigError("surface_tree must be a path->text mapping")
    tree: dict[str, str] = {}
    for path, text in raw.items():
        rel = str(path)
        if not rel or rel.startswith("/") or "\\" in rel or ".." in Path(rel).parts:
            raise ConfigError(f"invalid surface_tree path: {rel!r}")
        if rel.startswith(".hkit/"):
            tree[rel] = text
    violations = surface.validate_tree(SurfaceSpec.PROJECT_SKILLS, tree)
    if violations:
        raise ConfigError("invalid surface_tree: " + "; ".join(violations))
    return tree


def _commit_staged(staging: Path, runner: Callable[..., Any]) -> bool:
    """Commit the patch / surface_tree staged in the disposable worktree."""
    _git(["add", "-A"], staging, runner)
    clean = runner(["git", "diff", "--cached", "--quiet"], cwd=staging)
    if getattr(clean, "returncode", 1) == 0:
        return False
    _git(["commit", "-qm", "chore(harness): land weekly calibration"], staging, runner)
    return True


def apply_landing(
    repo: str | Path,
    evidence: Mapping[str, Any],
    *,
    config=None,
    date=None,
    mode=None,
    run_fn=None,
    verify_fn=None,
    judge_fn=None,
    push_fn=None,
    pr_fn=None,
) -> dict[str, Any]:
    """Write an inline evidence report and apply the configured landing mode.

    ``staging_branch`` and ``draft_pr`` operate in a disposable ``git worktree``
    under ``.storage/`` and never mutate the active checkout. Auto-approve is
    always ignored, regardless of environment.
    """
    root = Path(repo)
    cfg = config or load_calibration_config(root)
    if cfg is None or not cfg.weekly_calibrate:
        return _disabled()
    chosen = mode or cfg.landing_mode
    if chosen not in LANDING_MODES:
        raise ConfigError(f"unsupported landing.mode: {chosen!r}")
    stamp, runner = _stamp(date), run_fn or _run_default
    patch = str(evidence.get("harness_diff", "")).strip()
    surface_tree = _landable_surface_tree(evidence)
    reports = root / REPORTS_REL
    reports.mkdir(parents=True, exist_ok=True)
    report_path = reports / f"weekly-{stamp}.md"
    _atomic_write(report_path, render_evidence_markdown(evidence))
    patch_rel = reports / f"weekly-{stamp}.patch"
    if patch:
        _atomic_write(patch_rel, redact_text(patch)[0] + "\n")
    result: dict[str, Any] = {
        "status": "completed",
        "mode": chosen,
        "report": str(report_path),
        "auto_approve_ignored": auto_approve_ignored(),
        "auto_merge": False,
    }
    if chosen == "report_only":
        if patch:
            result["patch"] = str(patch_rel)
        return result

    # Strictly non-mutating: branch work happens in a throwaway worktree.
    staging, branch = root / STAGING_REL / f"weekly-{stamp}", f"chore/harness-weekly-{stamp}"
    _git(["worktree", "add", "-b", branch, str(staging), "HEAD"], root, runner)
    try:
        if patch:
            _atomic_write(staging / "harness.diff", redact_text(patch)[0] + "\n")
        if surface_tree:
            surface.write_tree(SurfaceSpec.PROJECT_SKILLS, surface_tree, staging)
        _commit_staged(staging, runner)
        verify_fn = verify_fn or (lambda wt, **kw: runner(_verify_command(wt), cwd=wt))
        verified = verify_fn(staging, ratchet=True, mode=chosen)
        result["verify"] = verified if isinstance(verified, dict) else {"status": str(verified)}
        if evidence.get("judge") is not None:
            judge_fn = judge_fn or (
                lambda argv, **kw: runner(list(JUDGE_ARGV) + [str(kw.get("repo", staging))])
            )
            judged = judge_fn(list(JUDGE_ARGV) + [str(staging)], repo=staging)
            result["judge"] = judged if isinstance(judged, dict) else {"status": str(judged)}
        if chosen == "draft_pr" and (patch or surface_tree):
            push_fn = push_fn or (
                lambda br, **kw: runner(["git", "push", "origin", br], cwd=kw.get("repo", staging))
            )
            push_fn(branch, repo=staging)
            pr_fn = pr_fn or (
                lambda br, **kw: runner(
                    ["gh", "pr", "create", "--draft", "--head", br], cwd=kw.get("repo", staging)
                )
            )
            created = pr_fn(branch, repo=staging)
            result["draft_pr"] = created if isinstance(created, dict) else {"status": str(created)}
            result["draft_pr_count"] = 1
        result["branch"] = branch
        return result
    finally:
        _git(["worktree", "remove", "--force", str(staging)], root, runner)
        _git(["branch", "-D", branch], root, runner)


def _pop_queue(repo: Path, limit: int) -> list[dict[str, Any]]:
    """Pop up to ``limit`` cases from the queue, rewriting the remainder."""
    path = repo / QUEUE_REL
    if not path.is_file():
        return []
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise ConfigError("weekly_queue.json is malformed") from exc
    cases = data.get("cases", []) if isinstance(data, dict) else []
    if not isinstance(cases, list):
        raise ConfigError("weekly_queue.json cases must be an array")
    popped, kept = cases[:limit], cases[limit:]
    _atomic_write(path, json.dumps({**data, "cases": kept}, indent=2, sort_keys=True) + "\n")
    return popped


def _library_context(repo: Path, cfg: CalibrationConfig) -> str:
    if not (cfg.library_enabled and cfg.library_inject):
        return ""
    library = Library(repo, root=(cfg.raw.get("library") or {}).get("root"))
    return library.render_for_propose()


def weekly_calibrate(
    repo: str | Path,
    *,
    config=None,
    date=None,
    dry_run=False,
    cycle_fn=None,
    run_fn=None,
    apply_landing_fn=None,
    judge_argv=None,
) -> dict[str, Any]:
    """Pop queue cases, run one bounded calibration cycle, then optionally land."""
    root = Path(repo)
    cfg = config or load_calibration_config(root)
    if cfg is None or not cfg.weekly_calibrate:
        return _disabled()
    cases = _pop_queue(root, max(1, cfg.base.max_cases_per_cycle))
    if not cases:
        return {
            "status": "completed",
            "decision": "KEEP_BASE",
            "reason": "empty queue",
            "mutations": 0,
            "active_tokens": 0,
            "spent_usd": 0.0,
        }
    context = _library_context(root, cfg)
    if context and cycle_fn is None:
        for case in cases:
            case["library_context"] = context
    cycle_kwargs: dict[str, Any] = {
        "repo": root,
        "config": cfg.base,
        "cases": cases,
        "dry_run": bool(dry_run),
    }
    outcome = (cycle_fn or recursion.run_cycle)(**cycle_kwargs)
    if outcome.get("decision"):
        decision = str(outcome["decision"])
    elif outcome.get("cases"):
        decision = str(outcome["cases"][0].get("decision") or "KEEP_BASE")
    else:
        decision = "KEEP_BASE"
    result: dict[str, Any] = {
        "status": outcome.get("status", "completed"),
        "decision": decision,
        "cases": len(cases),
        "active_tokens": int(outcome.get("active_tokens", 0) or 0),
        "spent_usd": float(outcome.get("spent_usd", 0.0) or 0.0),
        "mutations": 0,
    }
    if decision == "KEEP_BASE" or dry_run:
        return result

    # Compose won: optionally capture a judge scorecard via the canonical argv.
    judge_runner = run_fn or _run_default
    argv = list(judge_argv) if judge_argv is not None else list(JUDGE_ARGV) + [str(root)]
    evidence: dict[str, Any] = {"case_id": str(cases[0].get("case_id", "case")), **outcome}
    case_outcome = outcome["cases"][0] if outcome.get("cases") else {}
    if not isinstance(case_outcome, Mapping):
        case_outcome = {}
    raw_run_id = evidence.get("run_id") or case_outcome.get("run_id") or ""
    receipt_hash = str(evidence.get("receipt_hash") or case_outcome.get("receipt_hash") or "")
    run_id = str(raw_run_id or outcome.get("cycle_id") or "weekly")
    surface_tree = evidence.get("surface_tree") or case_outcome.get("surface_tree") or {}
    if raw_run_id:
        evidence["run_id"] = str(raw_run_id)
    if receipt_hash:
        evidence["receipt_hash"] = receipt_hash
    if surface_tree:
        evidence["surface_tree"] = surface_tree
    if any(arg == "hkit-judge" for arg in argv):
        evidence["judge"] = {"argv": argv}
        with contextlib.suppress(OSError, subprocess.SubprocessError):
            judge_runner(argv, cwd=root)
    if cfg.library_enabled and cfg.library_add_entry:
        lib = Library(root, root=(cfg.raw.get("library") or {}).get("root"))
        # Never write an unverified experience entry: surface the rejection.
        try:
            lib.add_entry(
                str(cases[0].get("case_id", "case")),
                cue=str(evidence.get("cue") or cases[0].get("input", "")),
                lesson=str(evidence.get("lesson") or decision),
                evidence={"run_id": run_id, "receipt_hash": receipt_hash},
                **({"surface_tree": surface_tree} if surface_tree else {}),
            )
        except ValueError as exc:
            result["library_rejected"] = str(exc)
    landed = (apply_landing_fn or apply_landing)(
        root, evidence, config=cfg, date=date, mode=cfg.landing_mode, run_fn=run_fn
    )
    result["landing"] = landed
    result["mutations"] = 1 if landed.get("status") == "completed" else 0
    return result


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="hkit-calibrate")
    sub = parser.add_subparsers(dest="cmd", required=True)
    mine = sub.add_parser("daily-mine", help="rank pain cases into the weekly queue")
    mine.add_argument("--repo", required=True)
    mine.add_argument("--gold")
    mine.add_argument("--date")
    mine.add_argument("--format", choices=("json",), default="json")
    weekly = sub.add_parser("weekly-calibrate", help="run one bounded calibration cycle")
    weekly.add_argument("--repo", required=True)
    weekly.add_argument("--dry-run", action="store_true")
    weekly.add_argument("--date")
    weekly.add_argument("--format", choices=("json",), default="json")
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = _build_parser().parse_args(argv)
    try:
        cfg = load_calibration_config(args.repo)
    except ConfigError as exc:
        print(f"hkit-calibrate: {exc}", file=sys.stderr)
        return 2
    if cfg is None:
        _emit(_disabled())
        return 0
    if args.cmd == "daily-mine":
        result = daily_mine(args.repo, config=cfg, gold=args.gold, date=args.date)
    else:
        result = weekly_calibrate(args.repo, config=cfg, date=args.date, dry_run=args.dry_run)
    _emit(result)
    return 2 if result.get("status") == "error" else 0


if __name__ == "__main__":  # pragma: no cover
    raise SystemExit(main())
