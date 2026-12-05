"""Loader fail-closed de gauntlet.yaml (MVP1_SPEC.md §5)."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import Any

import yaml


class ConfigError(Exception):
    """Configuração inválida: mapeado para exit code 2."""


@dataclass(frozen=True)
class Config:
    version: int
    task: str
    scope: dict[str, Any]
    verify: dict[str, Any]
    builder: dict[str, Any]
    limits: dict[str, Any]
    cost: dict[str, Any]
    review: dict[str, Any]
    plan: dict[str, Any]
    mode: str
    best_of_n: dict[str, Any]
    policies: dict[str, Any]
    lanes: list[dict[str, Any]]
    repo: str
    base_dir: str
    run_dir: str


REVIEWERS = ("correctness", "security", "simplicity", "edge_cases")
MODES = ("single", "loop", "council_loop", "auto")


def _non_negative(value: Any, label: str) -> float:
    if not isinstance(value, (int, float)) or isinstance(value, bool) or value < 0:
        raise ConfigError(f"{label} deve ser >= 0")
    return float(value)


def _default_review_adapter() -> str:
    # Reviewers reais e determinísticos (stdlib): o módulo lê GAUNTLET_REVIEW_INPUT.
    python = __import__("sys").executable
    return f'{python} -m gauntlet.reviewers {{reviewer}} "$GAUNTLET_REVIEW_INPUT"'


def _default_plan_adapter() -> str:
    # Planner determinístico (stdlib): lê GAUNTLET_PLAN_INPUT e imprime plan.json.
    python = __import__("sys").executable
    return f'{python} -m gauntlet.planner "$GAUNTLET_PLAN_INPUT"'


def _parse_review(data: dict[str, Any], *, timeout_default: float) -> dict[str, Any]:
    raw = data.get("review")
    if raw is None:
        raw = {}
    if not isinstance(raw, dict):
        raise ConfigError("review deve ser um mapeamento")
    enabled = raw.get("enabled", False)
    if not isinstance(enabled, bool):
        raise ConfigError("review.enabled deve ser booleano")
    reviewers = raw.get("reviewers", list(REVIEWERS))
    if not isinstance(reviewers, list) or not reviewers:
        raise ConfigError("review.reviewers deve ser lista nao vazia")
    if len(set(reviewers)) != len(reviewers):
        raise ConfigError("review.reviewers nao pode ter duplicatas")
    for r in reviewers:
        if r not in REVIEWERS:
            raise ConfigError(f"reviewer desconhecido: {r}")
    timeout_seconds = raw.get("timeout_seconds", timeout_default)
    if (
        not isinstance(timeout_seconds, (int, float))
        or isinstance(timeout_seconds, bool)
        or timeout_seconds <= 0
    ):
        raise ConfigError("review.timeout_seconds deve ser > 0")
    adapter = raw.get("adapter")
    if adapter is None:
        adapter = _default_review_adapter()
    if not isinstance(adapter, str) or not adapter.strip():
        raise ConfigError("review.adapter deve ser comando nao vazio")
    return {
        "enabled": enabled,
        "reviewers": list(reviewers),
        "timeout_seconds": float(timeout_seconds),
        "adapter": adapter.strip(),
    }


def _parse_plan(data: dict[str, Any], *, timeout_default: float) -> dict[str, Any]:
    raw = data.get("plan")
    if raw is None:
        raw = {}
    if not isinstance(raw, dict):
        raise ConfigError("plan deve ser um mapeamento")
    enabled = raw.get("enabled", False)
    if not isinstance(enabled, bool):
        raise ConfigError("plan.enabled deve ser booleano")
    timeout_seconds = raw.get("timeout_seconds", timeout_default)
    if (
        not isinstance(timeout_seconds, (int, float))
        or isinstance(timeout_seconds, bool)
        or timeout_seconds <= 0
    ):
        raise ConfigError("plan.timeout_seconds deve ser > 0")
    adapter = raw.get("adapter")
    if adapter is None:
        adapter = _default_plan_adapter()
    if not isinstance(adapter, str) or not adapter.strip():
        raise ConfigError("plan.adapter deve ser comando nao vazio")
    return {
        "enabled": enabled,
        "timeout_seconds": float(timeout_seconds),
        "adapter": adapter.strip(),
    }


def _parse_best_of_n(data: dict[str, Any]) -> dict[str, Any]:
    raw = data.get("best_of_n")
    if raw is None:
        raw = {}
    if not isinstance(raw, dict):
        raise ConfigError("best_of_n deve ser um mapeamento")
    enabled = raw.get("enabled", False)
    if not isinstance(enabled, bool):
        raise ConfigError("best_of_n.enabled deve ser booleano")
    n = raw.get("n", 1)
    if not isinstance(n, int) or isinstance(n, bool) or n < 1:
        raise ConfigError("best_of_n.n deve ser inteiro >= 1")
    max_attempts = raw.get("max_attempts", 3)
    if not isinstance(max_attempts, int) or isinstance(max_attempts, bool) or max_attempts < 1:
        raise ConfigError("best_of_n.max_attempts deve ser inteiro >= 1")
    if n > max_attempts:
        raise ConfigError("best_of_n.n nao pode exceder max_attempts")
    isolated = raw.get("isolated_workdir", False)
    if not isinstance(isolated, bool):
        raise ConfigError("best_of_n.isolated_workdir deve ser booleano")
    isolation = raw.get("isolation")
    if isolation is None:
        isolation = "copy" if isolated else "none"
    if not isinstance(isolation, str) or isolation not in {"none", "copy", "worktree"}:
        raise ConfigError("best_of_n.isolation deve ser none|copy|worktree")
    if isolation != "none":
        isolated = True
    return {
        "enabled": enabled,
        "n": n,
        "max_attempts": max_attempts,
        "isolated_workdir": isolated,
        "isolation": isolation,
    }


def _parse_policies(data: dict[str, Any]) -> dict[str, Any]:
    raw = data.get("policies")
    if raw is None:
        raw = {}
    if not isinstance(raw, dict):
        raise ConfigError("policies deve ser um mapeamento")
    require_clean_scope = raw.get("require_clean_scope", True)
    if not isinstance(require_clean_scope, bool):
        raise ConfigError("policies.require_clean_scope deve ser booleano")
    max_critical = raw.get("max_critical_findings")
    if max_critical is not None and (
        not isinstance(max_critical, int) or isinstance(max_critical, bool) or max_critical < 0
    ):
        raise ConfigError("policies.max_critical_findings deve ser inteiro >= 0 ou null")
    auto_merge = raw.get("auto_merge", False)
    if auto_merge is not False:
        raise ConfigError("policies.auto_merge deve ser false (auto-merge proibido)")
    return {
        "require_clean_scope": require_clean_scope,
        "max_critical_findings": max_critical,
        "auto_merge": False,
    }


def _parse_lanes(data: dict[str, Any]) -> list[dict[str, Any]]:
    raw = data.get("lanes")
    if raw is None:
        return []
    if not isinstance(raw, list):
        raise ConfigError("lanes deve ser uma lista")
    lanes: list[dict[str, Any]] = []
    seen: set[str] = set()
    for i, item in enumerate(raw):
        if not isinstance(item, dict):
            raise ConfigError(f"lanes[{i}] deve ser um mapeamento")
        name = item.get("name")
        if not isinstance(name, str) or not name.strip():
            raise ConfigError(f"lanes[{i}].name deve ser string não vazia")
        if name in seen:
            raise ConfigError(f"lanes[{i}].name duplicado: {name}")
        seen.add(name)
        paths = item.get("paths", [])
        if not isinstance(paths, list) or not all(isinstance(p, str) and p.strip() for p in paths):
            raise ConfigError(f"lanes[{i}].paths deve ser lista de strings")
        commands = item.get("commands", [])
        if not isinstance(commands, list) or not all(
            isinstance(c, str) and c.strip() for c in commands
        ):
            raise ConfigError(f"lanes[{i}].commands deve ser lista de strings")
        lanes.append(
            {
                "name": name.strip(),
                "paths": [p.strip() for p in paths],
                "commands": [c.strip() for c in commands],
                "description": str(item.get("description") or "").strip(),
            }
        )
    # fail-closed: overlapping ownership is ambiguous
    owned: dict[str, str] = {}
    for lane in lanes:
        for p in lane["paths"]:
            norm = p.replace("\\", "/").lstrip("./")
            if norm in owned:
                raise ConfigError(
                    f"lanes possuem ownership ambíguo para '{norm}': {owned[norm]} e {lane['name']}"
                )
            owned[norm] = lane["name"]
    return lanes


def _resolve_mode(data: dict[str, Any], review_enabled: bool, plan_enabled: bool) -> str:
    raw = data.get("mode", "loop")
    if not isinstance(raw, str) or raw not in MODES:
        raise ConfigError(f"mode deve ser um de: {', '.join(MODES)}")
    if raw == "auto":
        return "auto"
    if raw == "single":
        # single: sem fix/review pesado; plan/council não se aplica.
        return raw
    if raw == "council_loop":
        return raw
    # loop: modo padrão; preserva compatibilidade.
    if plan_enabled and not review_enabled:
        # explicit plan enabled in loop is allowed as pre-build stage.
        return raw
    return raw


def load(path: str | Path) -> Config:
    p = Path(path)
    try:
        data = yaml.safe_load(p.read_text(encoding="utf-8"))
    except (OSError, yaml.YAMLError) as exc:
        raise ConfigError(f"nao foi possivel ler {p}: {exc}") from exc
    if not isinstance(data, dict):
        raise ConfigError("config deve ser um mapeamento YAML")
    if data.get("version") != 1:
        raise ConfigError("version deve ser 1")

    task, task_file = data.get("task"), data.get("task_file")
    if task and task_file:
        raise ConfigError("task e task_file sao exclusivos")
    if task_file:
        tp = Path(task_file)
        if not tp.is_absolute():
            tp = p.parent / tp
        try:
            task = tp.read_text(encoding="utf-8")
        except OSError as exc:
            raise ConfigError(f"task_file invalido: {exc}") from exc
    if not isinstance(task, str) or not task.strip():
        raise ConfigError("task (ou task_file) e obrigatorio")

    verify = data.get("verify") or {}
    commands = verify.get("commands") or []
    if not commands or not all(isinstance(c, str) and c.strip() for c in commands):
        raise ConfigError("verify.commands deve ter ao menos um comando")
    if not isinstance(verify.get("hkit_verify", False), bool):
        raise ConfigError("verify.hkit_verify deve ser booleano")

    builder = data.get("builder") or {}
    for key in ("command", "fix_command"):
        if key in builder and (not isinstance(builder[key], str) or not builder[key].strip()):
            raise ConfigError(f"builder.{key} deve ser um comando nao vazio")
    if "repo" in builder and not isinstance(builder["repo"], str):
        raise ConfigError("builder.repo deve ser um caminho")

    limits = data.get("limits") or {}
    for key in ("max_rounds", "timeout_seconds", "budget_usd"):
        value = limits.get(key)
        if not isinstance(value, (int, float)) or isinstance(value, bool) or value <= 0:
            raise ConfigError(f"limits.{key} deve ser > 0")

    cost = data.get("cost") or {}
    if not isinstance(cost, dict):
        raise ConfigError("cost deve ser um mapeamento")
    spent_usd = _non_negative(cost.get("spent_usd", 0.0), "cost.spent_usd")
    per_round_usd = _non_negative(cost.get("per_round_usd", 0.0), "cost.per_round_usd")
    cost_command = cost.get("command")
    if cost_command is not None and (not isinstance(cost_command, str) or not cost_command.strip()):
        raise ConfigError("cost.command deve ser um comando nao vazio")
    review = _parse_review(data, timeout_default=float(limits["timeout_seconds"]))
    plan = _parse_plan(data, timeout_default=float(limits["timeout_seconds"]))
    best_of_n = _parse_best_of_n(data)
    policies = _parse_policies(data)
    lanes = _parse_lanes(data)
    mode = _resolve_mode(data, review_enabled=review["enabled"], plan_enabled=plan["enabled"])

    # Mode semantics: preserve current behavior by default.
    if mode == "single":
        limits = {**limits, "max_rounds": 1}
        review = {**review, "enabled": False}
        plan = {**plan, "enabled": False}
        best_of_n = {**best_of_n, "enabled": False}
    elif mode == "council_loop":
        plan = {**plan, "enabled": True}

    return Config(
        version=1,
        task=task,
        scope=data.get("scope") or {"paths": [], "max_files": 5},
        verify=verify,
        builder=builder,
        limits=limits,
        cost={
            "spent_usd": spent_usd,
            "per_round_usd": per_round_usd,
            "command": cost_command.strip() if isinstance(cost_command, str) else None,
        },
        review=review,
        plan=plan,
        mode=mode,
        best_of_n=best_of_n,
        policies=policies,
        lanes=lanes,
        repo=str(builder.get("repo", data.get("repo", "."))),
        base_dir=str(p.parent.resolve()),
        run_dir=str(data.get("run_dir", ".storage/gauntlet/runs")),
    )
