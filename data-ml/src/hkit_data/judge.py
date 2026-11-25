"""Opt-in, deterministic PR judge core (E1-T01).

No network calls and no System-2 execution here: E1-T02 owns ``judge_cascade.py``.
All scoring is repo-only and reproducible ($0.00 spend).
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path
from typing import Any

import jsonschema
import yaml
from referencing import Registry, Resource

from hkit_data.reporting import score_report
from hkit_data.verify_common import git_sha, load_schema

CONFIG_SCHEMA = "judge_config.schema.json"
SCORECARD_SCHEMA = "pr_scorecard.schema.json"
MAX_FILE_LINES = 750
MAX_CLAUDE_MD_LINES = 80
DEFAULT_PASS_THRESHOLD = 75.0
STOP_HOOK_TIMEOUT = 30
GIT_TIMEOUT = 10
OK_RULE = "HG-STOP-OK"


class ConfigError(Exception):
    """Invalid or unreadable opt-in judge configuration."""


def _schema_validator(name: str) -> jsonschema.Draft202012Validator:
    """Build a Draft 2020-12 validator able to resolve repo-local ``$ref``s."""
    schema = load_schema(name)
    task = load_schema("task_report.schema.json")
    verdict = load_schema("validation_verdict.schema.json")
    # Register by bare file name to match the repo's relative ``$ref`` convention,
    # and by $id so self-contained refs resolve too.
    registry = Registry()
    for doc, filename in (
        (task, "task_report.schema.json"),
        (verdict, "validation_verdict.schema.json"),
    ):
        registry = registry.with_resource(filename, Resource.from_contents(doc))
        registry = registry.with_resource(str(doc["$id"]), Resource.from_contents(doc))
    return jsonschema.Draft202012Validator(schema, registry=registry)


def validate_config(config: Any) -> dict[str, Any]:
    """Fail closed on an invalid judge config (bad shape/type/unknown key/version)."""
    if not isinstance(config, dict):
        raise ConfigError("judge config must be a YAML mapping")
    try:
        _schema_validator(CONFIG_SCHEMA).validate(config)
    except jsonschema.ValidationError as exc:
        loc = ".".join(str(p) for p in exc.absolute_path) or "<root>"
        raise ConfigError(f"invalid judge config at {loc}: {exc.message}") from exc
    return config


def load_config(repo: Path, base: str | None) -> dict[str, Any] | None:
    """Load config from the base commit only (PR head cannot self-disable).

    Returns ``None`` when no config exists at the trusted source.
    Raises ``ConfigError`` on malformed YAML or a schema violation.
    """
    if base:
        try:
            done = subprocess.run(
                ["git", "-C", str(repo), "show", f"{base}:.hkit/judge.yaml"],
                capture_output=True,
                text=True,
                check=False,
                timeout=GIT_TIMEOUT,
            )
        except (OSError, subprocess.SubprocessError) as exc:
            raise ConfigError(f"cannot read base judge config: {exc}") from exc
        if done.returncode != 0:
            return None
        raw = done.stdout
    else:
        path = repo / ".hkit" / "judge.yaml"
        if not path.is_file():
            return None
        try:
            raw = path.read_text(encoding="utf-8")
        except OSError as exc:
            raise ConfigError(f"cannot read judge config: {exc}") from exc
    try:
        parsed = yaml.safe_load(raw)
    except yaml.YAMLError as exc:
        raise ConfigError(f"invalid judge YAML: {exc}") from exc
    return validate_config(parsed)


def _config_flags(config: dict[str, Any] | None) -> tuple[bool, float, str]:
    """Return (enabled, pass_threshold, enforcement) with safe defaults."""
    if not config:
        return False, DEFAULT_PASS_THRESHOLD, "advisory"
    scorecard = config.get("scorecard") or {}
    system2 = config.get("system2") or {}
    enabled = bool(config.get("enabled", False)) and bool(scorecard.get("enabled", False))
    threshold = float(scorecard.get("pass_threshold", DEFAULT_PASS_THRESHOLD))
    enforcement = str(system2.get("enforcement", "advisory"))
    return enabled, threshold, enforcement


def _stop_receipt(repo: Path) -> dict[str, Any] | None:
    """Run the fail-closed stop gate with no stdin; return its parsed JSON payload."""
    try:
        done = subprocess.run(
            ["hkit", "hook", "stop", "--repo", str(repo)],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            check=False,
            timeout=STOP_HOOK_TIMEOUT,
        )
        payload = json.loads(done.stdout)
    except (OSError, subprocess.SubprocessError, ValueError):
        return None
    return payload if isinstance(payload, dict) else None


def _slop_budget(repo: Path) -> tuple[float, str]:
    """Repo-only slop/budget fact from the derived baseline (never OTLP)."""
    path = repo / ".storage" / "slop-baseline.json"
    if not path.is_file():
        return 0.0, "missing .storage/slop-baseline.json"
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return 0.0, "unreadable slop baseline"
    max_lines = int(data.get("max_file_lines", 0))
    suppression = int(data.get("suppression_count", 0))
    claude_md = int(data.get("claude_md_lines", 0))
    if max_lines <= MAX_FILE_LINES and suppression == 0 and claude_md <= MAX_CLAUDE_MD_LINES:
        return 100.0, (
            f"baseline max_file_lines={max_lines}, suppression_count={suppression}, "
            f"claude_md_lines={claude_md}"
        )
    return 0.0, (
        f"budget drift: max_file_lines={max_lines}, suppression_count={suppression}, "
        f"claude_md_lines={claude_md}"
    )


def _tree_hash_prefix(repo: Path) -> str:
    """Deterministic prefix from the commit tree (repo-only, no timestamps)."""
    try:
        done = subprocess.run(
            ["git", "-C", str(repo), "rev-parse", "HEAD^{tree}"],
            capture_output=True,
            text=True,
            check=False,
            timeout=GIT_TIMEOUT,
        )
        out = done.stdout.strip()
    except (OSError, subprocess.SubprocessError):
        out = ""
    return out[:12] if len(out) >= 7 else "000000000000"


def _base_for_name(base: str | None) -> str:
    return (base or "none")[:12]


def deterministic_scorecard(
    repo: Path,
    *,
    config: dict[str, Any] | None,
    base: str | None,
) -> dict[str, Any]:
    """Build a fully-validated $0 scorecard from repo-only deterministic facts."""
    enabled, threshold, enforcement = _config_flags(config)
    receipt = _stop_receipt(repo)
    rule_id = receipt.get("rule_id") if receipt else None
    rule_id = str(rule_id) if isinstance(rule_id, str) else None
    receipt_ok = rule_id == OK_RULE

    budget_score, budget_notes = _slop_budget(repo)
    gates = [
        {
            "id": OK_RULE,
            "tier": "P0",
            "status": "PASS" if receipt_ok else "FAIL",
            "evidence": (f"hkit hook stop returned rule_id={rule_id!r} (required {OK_RULE})"),
        },
        {
            "id": "SLOP-BUDGET",
            "tier": "P1",
            "status": "PASS" if budget_score >= 100 else "FAIL",
            "evidence": budget_notes,
        },
    ]
    pillars = [
        {
            "id": "verification_and_layers",
            "weight": 0.55,
            "score": 100.0 if receipt_ok else 0.0,
            "status": "PASS" if receipt_ok else "FAIL",
            "notes": "fresh HG-STOP-OK receipt verified with stdin=DEVNULL",
        },
        {
            "id": "slop_and_budget_discipline",
            "weight": 0.45,
            "score": budget_score,
            "status": "PASS" if budget_score >= 100 else "FAIL",
            "notes": budget_notes,
        },
    ]
    scored = score_report(
        {
            "hard_gates": gates,
            "pillars": pillars,
        },
        threshold,
    )
    return {
        "schema_version": "pr_scorecard/1",
        "git_sha": git_sha(repo),
        "base_sha": base,
        "judge_path": "deterministic_only" if enabled else "disabled",
        "enforcement": enforcement,
        "verdict": scored["verdict"],
        "effective_score": scored["effective_score"],
        "grade": scored["grade"],
        "score_interval": scored["score_interval"],
        "evidence_coverage": 1.0,
        "hard_gates": gates,
        "pillars": pillars,
        "jev_summary": None,
        "validation_verdict": None,
        "receipt_rule_id": rule_id,
    }


def validate_scorecard(scorecard: dict[str, Any]) -> None:
    """Fail closed if the produced scorecard violates its schema."""
    try:
        _schema_validator(SCORECARD_SCHEMA).validate(scorecard)
    except jsonschema.ValidationError as exc:
        loc = ".".join(str(p) for p in exc.absolute_path) or "<root>"
        raise ConfigError(f"invalid PR scorecard at {loc}: {exc.message}") from exc


def _default_output(repo: Path, scorecard: dict[str, Any], base: str | None) -> Path:
    name = f"{scorecard['git_sha']}_{_base_for_name(base)}_{_tree_hash_prefix(repo)}.json"
    return repo / ".storage" / "judge" / name


def run_pr(repo: Path, base: str | None, output: Path | None) -> dict[str, Any]:
    """Orchestrate config load -> deterministic scoring -> validation -> persistence."""
    config = load_config(repo, base)
    scorecard = deterministic_scorecard(repo, config=config, base=base)
    validate_scorecard(scorecard)
    target = output or _default_output(repo, scorecard, base)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(scorecard, indent=2) + "\n", encoding="utf-8")
    return scorecard


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="hkit opt-in PR judge (E1-T01, $0 deterministic)")
    sub = parser.add_subparsers(dest="cmd", required=True)

    pr = sub.add_parser("pr", help="score a PR against the trusted judge config")
    pr.add_argument("--repo", type=Path, default=Path("."))
    pr.add_argument("--base", help="base commit SHA to read .hkit/judge.yaml from")
    pr.add_argument("--output", type=Path, help="override the .storage/judge persistence path")
    pr.add_argument("--format", choices=["json"], default="json")

    compare = sub.add_parser("compare", help="placeholder for E1-T02 cascade comparison")
    compare.add_argument("--repo", type=Path, default=Path("."))

    args = parser.parse_args(argv)
    if args.cmd == "compare":
        print("hkit-judge compare: not implemented (owned by E1-T02)", file=sys.stderr)
        return 3
    try:
        scorecard = run_pr(args.repo, args.base, args.output)
    except ConfigError as exc:
        print(f"hkit-judge: {exc}", file=sys.stderr)
        return 2
    print(json.dumps(scorecard, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
