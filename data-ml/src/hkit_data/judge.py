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
RISK_FIELDS = (
    "risk_class",
    "risk_floor",
    "risk_reasons",
    "risk_source",
    "risk_disagreement",
    "risk_policy_version",
)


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


def _int_field(node: dict[str, Any], key: str, default: int) -> int:
    """Accept a YAML integer only (bools are ints in Python but never a budget)."""
    value = node.get(key)
    return value if isinstance(value, int) and not isinstance(value, bool) else default


def project_slop_budget(repo: Path, base: str | None = None) -> dict[str, int]:
    """Read ``slop_budget`` from the trusted ``harness.yaml``; defaults 750/80/0.

    With ``base`` the budget comes from ``<base>:harness.yaml`` so a PR cannot
    raise its own ceiling (the same pattern as ``load_config``). The Rust
    config is the validator; here the judge stays advisory and never raises.
    """
    budget = {
        "max_file_lines": MAX_FILE_LINES,
        "claude_md_max_lines": MAX_CLAUDE_MD_LINES,
        "max_suppressions": 0,
    }
    if base:
        try:
            done = subprocess.run(
                ["git", "-C", str(repo), "show", f"{base}:harness.yaml"],
                capture_output=True,
                text=True,
                check=False,
                timeout=GIT_TIMEOUT,
            )
        except (OSError, subprocess.SubprocessError):
            return budget
        if done.returncode != 0:
            return budget
        raw = done.stdout
    else:
        path = repo / "harness.yaml"
        if not path.is_file():
            return budget
        try:
            raw = path.read_text(encoding="utf-8")
        except OSError:
            return budget
    try:
        parsed = yaml.safe_load(raw)
    except yaml.YAMLError:
        return budget
    if not isinstance(parsed, dict):
        return budget
    declared = parsed.get("slop_budget")
    if not isinstance(declared, dict):
        return budget
    for key in budget:
        budget[key] = _int_field(declared, key, budget[key])
    return budget


def _slop_budget(repo: Path, base: str | None = None) -> tuple[float, str]:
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
    budget = project_slop_budget(repo, base)
    if (
        max_lines <= budget["max_file_lines"]
        and suppression <= budget["max_suppressions"]
        and claude_md <= budget["claude_md_max_lines"]
    ):
        return 100.0, (
            f"baseline max_file_lines={max_lines}/{budget['max_file_lines']}, "
            f"suppression_count={suppression}/{budget['max_suppressions']}, "
            f"claude_md_lines={claude_md}/{budget['claude_md_max_lines']}"
        )
    return 0.0, (
        f"budget drift: max_file_lines={max_lines}/{budget['max_file_lines']}, "
        f"suppression_count={suppression}/{budget['max_suppressions']}, "
        f"claude_md_lines={claude_md}/{budget['claude_md_max_lines']}"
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


def _ai_assessment(
    repo: Path,
    config: dict[str, Any],
    base: str | None,
    *,
    receipt_summary: str,
    brief: str,
    implementer_family: str | None,
    jev_post: Any,
    system2_runner: Any,
    route_runner: Any,
) -> tuple[Any, Any, str, dict[str, Any], dict[str, Any]] | None:
    """Run the opt-in cascade; return semantic-pillar inputs or None when no AI verdict."""
    from hkit_data import judge_cascade as jc

    jev_cfg = config.get("jev") or {}
    s2_cfg = config.get("system2") or {}
    jev_on, s2_on = bool(jev_cfg.get("enabled")), bool(s2_cfg.get("enabled"))
    if not jev_on and not s2_on:
        return None
    files = jc.changed_files(repo, base)
    risk_hit_flag = jc.risk_hit(files, jc.merged_risk_paths(config))
    floor = jc.risk_floor(repo, base)
    risk = jc.risk_result(floor, None, [])
    jev_summary: dict[str, Any] | None = None
    escalated = False
    jev: dict[str, Any] = {}
    if jev_on:
        jev = jc.run_jev_pr(
            repo,
            config,
            brief=brief,
            receipt_summary=receipt_summary,
            base=base,
            post=jev_post,
            floor=floor,
        )
        keys = (
            "executed",
            "confidences",
            "min_confidence",
            "anti_slop_risk",
            "risk_hit",
            "escalate",
            "offline",
            "reason",
            "judge_path",
        )
        jev_summary = {key: jev.get(key) for key in keys}
        risk = {key: jev[key] for key in RISK_FIELDS if jev.get(key) is not None}
        escalated = bool(jev.get("escalate"))
        risk_hit_flag = risk_hit_flag or bool(jev.get("risk_hit"))
        if jev.get("judge_path") == "skipped_offline":
            return (jev_summary, None, "skipped_offline", {}, risk)
    verdict = None
    if s2_on:
        verdict = jc.run_system2_pr(
            repo,
            config,
            escalated=escalated,
            risk_hit_flag=risk_hit_flag,
            implementer_family=implementer_family,
            task_id="pr",
            state=jc.build_state(repo, brief, receipt_summary, base),
            system2_runner=system2_runner,
            route_runner=route_runner,
        )
    if verdict is not None:
        score, status = jc.verdict_score(verdict)
        judge_path = "escalated_system2"
        notes = f"System-2 gate={verdict['gate']} verdict={verdict['verdict']}"
    elif jev_on and jev.get("judge_path") == "jev_confident":
        score, status = 100.0, "PASS"
        judge_path = "jev_confident"
        notes = f"JEV confident min_confidence={jev.get('min_confidence')}"
    else:
        return None
    return (
        jev_summary,
        verdict,
        judge_path,
        {"score": score, "status": status, "notes": notes},
        risk,
    )


def deterministic_scorecard(
    repo: Path,
    *,
    config: dict[str, Any] | None,
    base: str | None,
    brief: str = "",
    implementer_family: str | None = None,
    jev_post: Any = None,
    system2_runner: Any = None,
    route_runner: Any = None,
) -> dict[str, Any]:
    """Build a fully-validated scorecard from repo-only facts plus opt-in AI gates."""
    enabled, threshold, enforcement = _config_flags(config)
    receipt = _stop_receipt(repo)
    rule_id = receipt.get("rule_id") if receipt else None
    rule_id = str(rule_id) if isinstance(rule_id, str) else None
    receipt_ok = rule_id == OK_RULE

    budget_score, budget_notes = _slop_budget(repo, base)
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
    jev_summary, validation_verdict, semantic = None, None, {}
    risk: dict[str, Any] = {}
    judge_path = "deterministic_only" if enabled else "disabled"
    # P0 FAIL never reaches the AI gates: no JEV, no System-2.
    ai = None
    if receipt_ok and enabled and config:
        ai = _ai_assessment(
            repo,
            config,
            base,
            receipt_summary=json.dumps(receipt, sort_keys=True),
            brief=brief,
            implementer_family=implementer_family,
            jev_post=jev_post,
            system2_runner=system2_runner,
            route_runner=route_runner,
        )
    has_semantic = bool(ai and ai[3])
    if ai:
        jev_summary, validation_verdict, judge_path, semantic, risk = ai
    pillars = [
        {
            "id": "verification_and_layers",
            "weight": 0.45 if has_semantic else 0.55,
            "score": 100.0 if receipt_ok else 0.0,
            "status": "PASS" if receipt_ok else "FAIL",
            "notes": "fresh HG-STOP-OK receipt verified with stdin=DEVNULL",
        },
        {
            "id": "slop_and_budget_discipline",
            "weight": 0.35 if has_semantic else 0.45,
            "score": budget_score,
            "status": "PASS" if budget_score >= 100 else "FAIL",
            "notes": budget_notes,
        },
    ]
    if has_semantic:
        pillars.append(
            {
                "id": "semantic_scope_and_review",
                "weight": 0.20,
                "score": semantic["score"],
                "status": semantic["status"],
                "notes": semantic["notes"],
            }
        )
    scored = score_report({"hard_gates": gates, "pillars": pillars}, threshold)
    scorecard = {
        "schema_version": "pr_scorecard/1",
        "git_sha": git_sha(repo),
        "base_sha": base,
        "judge_path": judge_path,
        "enforcement": enforcement,
        "verdict": scored["verdict"],
        "effective_score": scored["effective_score"],
        "grade": scored["grade"],
        "score_interval": scored["score_interval"],
        "evidence_coverage": scored["evidence_coverage"],
        "hard_gates": gates,
        "pillars": pillars,
        "jev_summary": jev_summary,
        "validation_verdict": validation_verdict,
        "receipt_rule_id": rule_id,
    }
    scorecard.update(risk)
    return scorecard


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


def run_pr(
    repo: Path,
    base: str | None,
    output: Path | None,
    *,
    brief: str = "",
    implementer_family: str | None = None,
    jev_post: Any = None,
    system2_runner: Any = None,
    route_runner: Any = None,
) -> dict[str, Any]:
    """Orchestrate config load -> scoring -> validation -> persistence."""
    config = load_config(repo, base)
    scorecard = deterministic_scorecard(
        repo,
        config=config,
        base=base,
        brief=brief,
        implementer_family=implementer_family,
        jev_post=jev_post,
        system2_runner=system2_runner,
        route_runner=route_runner,
    )
    validate_scorecard(scorecard)
    target = output or _default_output(repo, scorecard, base)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(scorecard, indent=2) + "\n", encoding="utf-8")
    return scorecard


def run_compare(
    repo: Path,
    *,
    task_id: str,
    candidate_a: str,
    candidate_b: str,
    seed: str = "",
    jev_post: Any = None,
    system2_runner: Any = None,
    route_runner: Any = None,
) -> tuple[int, dict[str, Any] | None]:
    """Blind A/B comparison; return (cli_code, result); 3 for no config/candidates."""
    from hkit_data import judge_cascade as jc

    config = load_config(repo, None)
    if not config or not config.get("enabled"):
        return 3, None
    if not candidate_a or not candidate_b:
        return 3, None
    jev_on = bool((config.get("jev") or {}).get("enabled"))
    s2_on = bool((config.get("system2") or {}).get("enabled"))
    if not jev_on and not s2_on:
        return 3, None
    result = jc.run_compare(
        repo,
        config,
        task_id=task_id,
        candidate_a=candidate_a,
        candidate_b=candidate_b,
        seed=seed,
        post=jev_post,
        system2_runner=system2_runner,
        route_runner=route_runner,
    )
    return 0, result


def main(
    argv: list[str] | None = None,
    *,
    jev_post: Any = None,
    system2_runner: Any = None,
    route_runner: Any = None,
) -> int:
    parser = argparse.ArgumentParser(description="hkit opt-in PR judge (E1-T01, $0 deterministic)")
    sub = parser.add_subparsers(dest="cmd", required=True)

    pr = sub.add_parser("pr", help="score a PR against the trusted judge config")
    pr.add_argument("--repo", type=Path, default=Path("."))
    pr.add_argument("--base", help="base commit SHA to read .hkit/judge.yaml from")
    pr.add_argument("--output", type=Path, help="override the .storage/judge persistence path")
    pr.add_argument("--brief", default="", help="bounded task brief passed to the cascade")
    pr.add_argument("--implementer-family", default=None, help="exclude this family from routing")
    pr.add_argument("--format", choices=["json"], default="json")

    compare = sub.add_parser("compare", help="blind A/B comparison via the JEV/System-2 cascade")
    compare.add_argument("--repo", type=Path, default=Path("."))
    compare.add_argument("--task-id", default="pr")
    compare.add_argument("--candidate-a", default="")
    compare.add_argument("--candidate-b", default="")
    compare.add_argument("--seed", default="")

    args = parser.parse_args(argv)
    if args.cmd == "compare":
        code, result = run_compare(
            args.repo,
            task_id=args.task_id,
            candidate_a=args.candidate_a,
            candidate_b=args.candidate_b,
            seed=args.seed,
            jev_post=jev_post,
            system2_runner=system2_runner,
            route_runner=route_runner,
        )
        if code == 0 and result is not None:
            print(json.dumps(result, indent=2))
        return code
    try:
        scorecard = run_pr(
            args.repo,
            args.base,
            args.output,
            brief=args.brief,
            implementer_family=args.implementer_family,
            jev_post=jev_post,
            system2_runner=system2_runner,
            route_runner=route_runner,
        )
    except ConfigError as exc:
        print(f"hkit-judge: {exc}", file=sys.stderr)
        return 2
    print(json.dumps(scorecard, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
