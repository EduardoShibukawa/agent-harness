"""Orquestração do loop mínimo: build -> verify -> decide -> fix.

Builder/fix usam adapter de comando quando `builder.command` está configurado;
caso contrário mantêm o stub explícito. O diff capturado é real (git), o custo é
reportado de forma honesta (injeção determinística; 0.0 se desconhecido).
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import time
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from . import builder as builder_mod
from . import memory as memory_mod
from . import plan_adapter, review_adapter
from . import scope as scope_mod
from .config import Config
from .decision import Decision, from_verify
from .plan import normalize_plan
from .redaction import redact_json
from .review import apply_reviews, normalize_review, review_feedback
from .self_eval import evaluate
from .store import RunStore, read_json, read_rounds
from .verifier import hkit_check, run_commands

EXIT_CODES = {"PASS": 0, "STOP": 1, "ESCALATE": 1}
BUILDER_STUB = "# Nenhuma mudança aplicada: Builder é stub (sem builder.command).\n"
DRY_RUN_PATCH = "# Dry-run: nenhum comando de build executado.\n"


def _decision_artifact(
    d: Decision,
    run_id: str,
    round_number: int,
    *,
    scope: dict[str, Any] | None = None,
    review: dict[str, Any] | None = None,
    mode: str | None = None,
    plan: dict[str, Any] | None = None,
    best_of_n: dict[str, Any] | None = None,
    mode_requested: str | None = None,
    mode_selected: str | None = None,
    mode_reason: str | None = None,
    lanes: dict[str, Any] | None = None,
) -> dict[str, Any]:
    artifact: dict[str, Any] = {
        "schema_version": 1,
        "run_id": run_id,
        "round": round_number,
        "outcome": d.outcome,
        "reason_code": d.reason_code,
        "terminal": d.terminal,
    }
    if mode:
        artifact["mode"] = mode
    if mode_requested:
        artifact["mode_requested"] = mode_requested
    if mode_selected:
        artifact["mode_selected"] = mode_selected
    if mode_reason:
        artifact["mode_reason"] = mode_reason
    if scope:
        artifact["scope"] = scope
    if review is not None:
        artifact["review"] = review
    if plan is not None:
        artifact["plan"] = {
            "status": plan.get("status"),
            "synthesis": plan.get("synthesis"),
            "proposals": len(plan.get("proposals", [])) if isinstance(plan, dict) else 0,
        }
    if best_of_n is not None:
        artifact["best_of_n"] = best_of_n
    if lanes is not None:
        artifact["lanes"] = {
            "execution": lanes.get("execution"),
            "parallel": lanes.get("parallel", False),
            "ownership_ok": lanes.get("ownership_ok"),
            "unowned_changed_files": lanes.get("unowned_changed_files", []),
            "count": len(lanes.get("lanes", [])),
        }
    return artifact


def _feedback(failed: list[dict[str, Any]]) -> str:
    """Handoff determinístico para a próxima rodada: checks falhos + excerpt redacionado."""
    lines = ["Checks falharam na rodada anterior:", ""]
    for check in failed:
        lines.append(f"- {check.get('command')} (exit {check.get('exit_code')})")
        excerpt = (check.get("excerpt") or "").strip()
        if excerpt:
            lines.append(f"  {excerpt}")
    return "\n".join(lines)


def _check_line(check: dict[str, Any]) -> str:
    status = "PASS" if check.get("passed") else "FAIL"
    name = check.get("name", check.get("command"))
    return f"- `{name}`: {status} (exit {check.get('exit_code')})"


def _review_finding_lines(review: dict[str, Any], *, limit: int = 3) -> list[str]:
    findings = [f for f in review.get("findings", []) if isinstance(f, dict)]
    lines: list[str] = []
    for finding in findings[:limit]:
        code = str(finding.get("reason_code") or "UNSPECIFIED")
        severity = str(finding.get("severity") or "low")
        evidence = str(finding.get("evidence") or "").strip()
        msg = str(finding.get("message") or "").strip()
        detail = msg if msg else evidence
        if evidence and msg:
            detail = f"{msg} — evidência: {evidence}"
        lines.append(f"  - [{severity}/{code}] {detail}")
    remaining = len(findings) - len(lines)
    if remaining > 0:
        lines.append(f"  - ... +{remaining} finding(s)")
    return lines


def _summary(
    config: Config,
    store: RunStore,
    decision: dict[str, Any],
    *,
    used: int,
    elapsed: float,
    spent_usd: float,
) -> str:
    reason = ""
    scope_info = decision.get("scope") or {}
    if scope_info.get("reason"):
        reason = f"\n- Motivo: {scope_info['reason']}"
    cost_info = read_json(store.path / "cost.json") or {}
    origin = cost_info.get("origin", "injected")
    if cost_info.get("error"):
        cost_note = f"ERRO ({origin}): {cost_info.get('error')}"
    elif origin == "command":
        cost_note = f"{spent_usd:.4f} USD (cost.command)"
    elif origin == "reported":
        cost_note = f"{spent_usd:.4f} USD (injetado via cost.*)"
    else:
        cost_note = "0.0000 USD (desconhecido; budget ainda checado em decide())"

    rounds = read_rounds(store.path)
    round_lines: list[str] = []
    for snapshot in rounds:
        rnd = snapshot.get("round")
        verify = snapshot.get("verify") or {}
        dec = snapshot.get("decision") or {}
        checks = verify.get("checks", []) if isinstance(verify, dict) else []
        round_lines.append(f"### Rodada {rnd}")
        round_lines.append(
            f"- Decisão: **{dec.get('outcome', '?')}** (`{dec.get('reason_code', '?')}`)"
        )
        if dec.get("scope", {}).get("reason"):
            round_lines.append(f"- Escopo: {dec['scope']['reason']}")
        patch_sum = snapshot.get("patch_summary") or {}
        patch_files = patch_sum.get("files") or []
        patch_art = snapshot.get("patch_artifact")
        patch_ref = f"`{patch_art}`" if patch_art else "(ausente)"
        files_str = ", ".join(f"`{f}`" for f in patch_files[:5]) or "nenhum arquivo"
        if len(patch_files) > 5:
            files_str += f", +{len(patch_files) - 5}"
        round_lines.append(
            f"- Patch: {patch_ref} "
            f"(+{patch_sum.get('added', 0)} -{patch_sum.get('removed', 0)}; {files_str})"
        )
        se = snapshot.get("self_eval") or {}
        if se:
            risks = ", ".join(se.get("risk_signals", [])) or "nenhum"
            rec = se.get("recommendation", "?")
            flaky = (se.get("stability") or {}).get("flaky_checks", [])
            flaky_s = ""
            if flaky:
                flaky_s = f" flaky={[f.get('name') for f in flaky]}"
            round_lines.append(
                f"- Self-eval: score={se.get('score')} "
                f"pass_rate={se.get('checks', {}).get('pass_rate')} "
                f"rec={rec} risks=[{risks}]{flaky_s}"
            )
        round_lines.append("- Checks:")
        if checks:
            round_lines.extend([f"  {_check_line(c)}" for c in checks])
        else:
            round_lines.append("  - nenhum")
        reviews = snapshot.get("reviews") or {}
        if reviews:
            round_lines.append("- Reviews:")
            for reviewer, review in sorted(reviews.items()):
                verdict = review.get("verdict", "?")
                severity = review.get("severity", "low")
                findings = review.get("findings", []) if isinstance(review, dict) else []
                round_lines.append(
                    f"  - `{reviewer}`: {verdict}/{severity} ({len(findings)} finding(s))"
                )
                round_lines.extend(_review_finding_lines(review))
        else:
            round_lines.append("- Reviews: nenhuma")
        round_lines.append("")

    if not round_lines:
        verify = read_json(store.path / "verify.json") or {}
        checks = verify.get("checks", [])
        round_lines = ["### Rodada 1", "- Checks:"]
        round_lines.extend([f"  {_check_line(c)}" for c in checks] or ["  - nenhum"])
        round_lines.append("")

    final_review = decision.get("review") or {}
    review_summary: list[str] = []
    if final_review:
        blocked = (
            ", ".join(
                f"{b['reviewer']}({b['reason_code']})" for b in final_review.get("blocked_by", [])
            )
            or "nenhum"
        )
        review_summary = [
            "## Review final",
            f"- Reviewers: {', '.join(final_review.get('reviewers', []))}",
            f"- Bloqueios honoráveis: {blocked}",
            f"- Concerns: {final_review.get('concerns', 0)}",
            f"- Erros/ignorados: {len(final_review.get('errors', []))} / "
            f"{len(final_review.get('ignored_blocks', []))}",
            "",
        ]

    plan_obj = read_json(store.path / "plan.json")
    plan_lines: list[str] = []
    if isinstance(plan_obj, dict):
        proposals = plan_obj.get("proposals", [])
        proposals_n = len(proposals) if isinstance(proposals, list) else 0
        plan_lines = [
            "## Plan",
            f"- Status: {plan_obj.get('status', '?')}",
            f"- Propostas: {proposals_n}",
            f"- Síntese: {plan_obj.get('synthesis', '')}",
            "",
        ]

    lanes_obj = read_json(store.path / "lanes.json")
    lanes_lines: list[str] = []
    if isinstance(lanes_obj, dict):
        lanes_lines = [
            "## Lanes",
            (
                f"- Execução: {lanes_obj.get('execution', 'sequential')} "
                f"(parallel={lanes_obj.get('parallel', False)})"
            ),
            f"- Ownership OK: {lanes_obj.get('ownership_ok')}",
            f"- Unowned: {', '.join(lanes_obj.get('unowned_changed_files', [])) or 'nenhum'}",
        ]
        for lane in lanes_obj.get("lanes", []):
            if isinstance(lane, dict):
                lanes_lines.append(
                    f"- `{lane.get('name')}`: paths={lane.get('paths', [])} "
                    f"changed={lane.get('owned_changed_files', [])}"
                )
        lanes_lines.append("")

    return "\n".join(
        [
            "# Summary",
            "",
            "## Tarefa",
            config.task.strip(),
            "",
            "## Resultado",
            f"- Decisão: **{decision['outcome']}** (`{decision['reason_code']}`){reason}",
            f"- Modo: {config.mode} "
            f"(requested={decision.get('mode_requested', config.mode)}, "
            f"reason={decision.get('mode_reason', 'configured')})",
            f"- Rodadas usadas: {used}",
            f"- Tempo decorrido: {elapsed:.2f}s",
            f"- Custo USD: {cost_note}",
            "",
            *plan_lines,
            *lanes_lines,
            "## Rodadas",
            *round_lines,
            *review_summary,
            "## Artefatos",
            f"`{store.path}`",
            "",
        ]
    )


def _attempt_score(decision: dict[str, Any], verify: dict[str, Any]) -> tuple:
    """Maior é melhor. Determinístico: PASS verde > mais checks passados > menos rounds."""
    checks = verify.get("checks", []) if isinstance(verify, dict) else []
    passed_checks = sum(1 for c in checks if c.get("passed"))
    total_checks = len(checks)
    outcome = decision.get("outcome")
    passed = 1 if outcome == "PASS" and verify.get("passed") else 0
    rounds = int(decision.get("round") or 9999)
    return (passed, passed_checks, -rounds, -total_checks + passed_checks)


def _resolve_cost(config: Config, rounds_used: int, *, cwd: Path | None = None) -> dict[str, Any]:
    cost = config.cost or {}
    cmd = cost.get("command")
    injected = (
        float(cost.get("spent_usd", 0.0)) + float(cost.get("per_round_usd", 0.0)) * rounds_used
    )
    if not cmd:
        origin = "reported" if injected > 0 else "injected"
        return {
            "schema_version": 1,
            "origin": origin,
            "spent_usd": round(injected, 6),
            "currency": "USD",
            "detail": "cost.spent_usd+per_round_usd*rounds",
        }
    try:
        env = os.environ.copy()
        env["GAUNTLET_ROUNDS_USED"] = str(rounds_used)
        p = subprocess.run(
            cmd,
            shell=True,
            cwd=str(cwd) if cwd else None,
            env=env,
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
        )
    except Exception as exc:  # noqa: BLE001
        return {
            "schema_version": 1,
            "origin": "command",
            "spent_usd": None,
            "currency": "USD",
            "error": f"cost command failed: {exc}",
        }
    out = (p.stdout or "").strip()
    if p.returncode != 0:
        return {
            "schema_version": 1,
            "origin": "command",
            "spent_usd": None,
            "currency": "USD",
            "error": f"cost command exit {p.returncode}: {out[:200]}",
        }
    try:
        parsed = json.loads(out)
    except Exception:
        try:
            parsed = float(out)
        except Exception:
            return {
                "schema_version": 1,
                "origin": "command",
                "spent_usd": None,
                "currency": "USD",
                "error": f"invalid cost output: {out[:200]}",
            }
    if isinstance(parsed, dict):
        val = parsed.get("cost")
        currency = parsed.get("currency", "USD")
    else:
        val = parsed
        currency = "USD"
    if currency != "USD":
        return {
            "schema_version": 1,
            "origin": "command",
            "spent_usd": None,
            "currency": str(currency),
            "error": "only USD supported",
        }
    if not isinstance(val, (int, float)) or isinstance(val, bool) or val < 0:
        return {
            "schema_version": 1,
            "origin": "command",
            "spent_usd": None,
            "currency": "USD",
            "error": f"invalid cost value: {val!r}",
        }
    return {
        "schema_version": 1,
        "origin": "command",
        "spent_usd": round(float(val), 6),
        "currency": "USD",
        "detail": "cost.command",
    }


def _build_lanes(config: Config, changed_files: list[str]) -> dict[str, Any] | None:
    lanes_cfg = config.lanes or []
    if not lanes_cfg:
        return None

    def owns(lane_paths: list[str], f: str) -> bool:
        fn = f.replace("\\", "/").lstrip("./")
        for p in lane_paths:
            pn = p.replace("\\", "/").lstrip("./")
            if fn == pn or fn.startswith(pn.rstrip("/") + "/"):
                return True
        return False

    lanes_out = []
    all_owned: set[str] = set()
    for lane in lanes_cfg:
        owned_files = [f for f in changed_files if owns(lane["paths"], f)]
        all_owned.update(owned_files)
        lanes_out.append(
            {
                "name": lane["name"],
                "paths": lane["paths"],
                "commands": lane.get("commands", []),
                "description": lane.get("description", ""),
                "owned_changed_files": owned_files,
                "status": "planned",
                "execution": "sequential",
            }
        )
    unowned = [f for f in changed_files if f not in all_owned]
    return {
        "schema_version": 1,
        "execution": "sequential",  # parallel execution not implemented; planning/enforcement only
        "parallel": False,
        "lanes": lanes_out,
        "changed_files": changed_files,
        "unowned_changed_files": unowned,
        "ownership_ok": len(unowned) == 0,
    }


def _write_best_of_n_summary(
    store: RunStore, attempts: list[dict[str, Any]], winner: dict[str, Any], config: Config
) -> dict[str, Any]:
    meta = {
        "schema_version": 1,
        "enabled": True,
        "n": config.best_of_n.get("n"),
        "max_attempts": config.best_of_n.get("max_attempts"),
        "isolated_workdir": bool(config.best_of_n.get("isolated_workdir", False)),
        "isolation": config.best_of_n.get(
            "isolation", "copy" if config.best_of_n.get("isolated_workdir") else "none"
        ),
        "winner_attempt": winner["attempt"],
        "attempts": attempts,
        "oracle": "deterministic_checks",
    }
    store.path.mkdir(parents=True, exist_ok=True)
    (store.path / "best_of_n.json").write_text(
        json.dumps(redact_json(meta), indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    return meta


def _git(repo: Path, *args: str) -> tuple[int, str]:
    p = subprocess.run(["git", *args], cwd=repo, capture_output=True, text=True, check=False)
    return p.returncode, (p.stdout or "") + (p.stderr or "")


def _prepare_isolation(repo: Path, workdir: Path, mode: str) -> tuple[Path | None, dict[str, Any]]:
    info: dict[str, Any] = {"mode": mode, "workdir": str(workdir), "cleanup": None, "error": None}
    if workdir.exists():
        shutil.rmtree(workdir, ignore_errors=True)
    if mode == "copy":
        ignore = shutil.ignore_patterns(
            ".storage", "__pycache__", ".pytest_cache", ".venv", "node_modules"
        )
        shutil.copytree(repo, workdir, ignore=ignore)
        info["cleanup"] = "rmtree"
        return workdir, info
    if mode == "worktree":
        code, out = _git(repo, "rev-parse", "--git-dir")
        if code != 0:
            info["error"] = f"not a git repo: {out.strip()[:200]}"
            return None, info
        workdir.parent.mkdir(parents=True, exist_ok=True)
        code, out = _git(repo, "worktree", "add", "--detach", str(workdir), "HEAD")
        if code != 0:
            info["error"] = f"git worktree add failed: {out.strip()[:200]}"
            return None, info
        info["cleanup"] = "worktree"
        return workdir, info
    info["error"] = f"unsupported isolation: {mode}"
    return None, info


def _cleanup_isolation(repo: Path, workdir: Path | None, info: dict[str, Any]) -> None:
    mode = info.get("cleanup")
    try:
        if mode == "worktree" and workdir is not None:
            _git(repo, "worktree", "remove", "--force", str(workdir))
            _git(repo, "worktree", "prune")
            if workdir.exists():
                shutil.rmtree(workdir, ignore_errors=True)
        elif mode == "rmtree" and workdir is not None and workdir.exists():
            shutil.rmtree(workdir, ignore_errors=True)
    except Exception:
        # best-effort cleanup; isolation metadata records intent
        pass


def _resolve_auto_mode(config: Config) -> tuple[str, str, dict[str, Any]]:
    """Seleção determinística de modo (heurística, não ML)."""
    limits = config.limits or {}
    scope = config.scope or {}
    max_rounds = int(limits.get("max_rounds", 1))
    budget = float(limits.get("budget_usd", 0.0))
    max_files = scope.get("max_files")
    paths = scope.get("paths") or []
    has_checks = bool((config.verify or {}).get("commands"))
    # memória: pass rate por modo
    mem_path = memory_mod.memory_path(config.run_dir)
    entries = memory_mod.read_memory(mem_path)
    by_mode: dict[str, dict[str, Any]] = {}
    for e in entries:
        m = str(e.get("mode") or "unknown")
        by_mode.setdefault(m, {"total": 0, "pass": 0})
        by_mode[m]["total"] += 1
        if e.get("outcome") == "PASS":
            by_mode[m]["pass"] += 1
    for _m, v in by_mode.items():
        v["pass_rate"] = round(v["pass"] / v["total"], 4) if v["total"] else 0.0

    reasons: list[str] = []
    selected = "loop"
    if not has_checks or max_rounds <= 1 or budget <= 0.5:
        selected = "single"
        reasons.append("orçamento/rounds curtos ou checks limitados")
    elif max_files is not None and int(max_files) > 8:
        selected = "council_loop"
        reasons.append("escopo amplo (max_files alto)")
    elif len(paths) >= 5:
        selected = "council_loop"
        reasons.append("muitos paths no escopo")
    else:
        selected = "loop"
        reasons.append("escopo moderado com checks determinísticos")

    # Ajuste leve por memória (determinístico): se escolhido é ruim e há alternativa melhor.
    chosen_rate = (by_mode.get(selected) or {}).get("pass_rate")
    best_alt = selected
    best_alt_rate = chosen_rate if chosen_rate is not None else -1.0
    for m in ("single", "loop", "council_loop"):
        r = (by_mode.get(m) or {}).get("pass_rate")
        if r is None:
            continue
        # só troca se diferença clara e alternativa tem amostras
        if by_mode[m]["total"] >= 2 and r >= best_alt_rate + 0.25:
            best_alt, best_alt_rate = m, r
    if best_alt != selected:
        reasons.append(f"memória favorece {best_alt} (pass_rate={best_alt_rate})")
        selected = best_alt

    return selected, "; ".join(reasons), {"by_mode": by_mode}


def execute(
    config: Config, store: RunStore, *, dry_run: bool = False
) -> tuple[int, dict[str, Any]]:
    """Executa o loop e retorna (exit_code, decision.json)."""
    limits = config.limits
    max_rounds = int(limits["max_rounds"])
    timeout = float(limits["timeout_seconds"])
    repo = Path(config.repo)
    if not repo.is_absolute():
        repo = Path(config.base_dir) / repo
    builder_cmd = (config.builder.get("command") or "").strip()
    fix_cmd = (config.builder.get("fix_command") or builder_cmd or "").strip()
    build_timeout = float(config.builder.get("timeout_seconds", timeout))
    injected_usd = float(config.cost.get("spent_usd", 0.0))
    per_round_usd = float(config.cost.get("per_round_usd", 0.0))
    if dry_run:
        build_timeout = 0.0

    store.write_task(config.task, dry_run=dry_run)
    store.write_changes(DRY_RUN_PATCH if dry_run else BUILDER_STUB)

    requested_mode = config.mode
    mode_selected = config.mode
    mode_reason = "configured"
    mode_info: dict[str, Any] = {}
    if config.mode == "auto":
        mode_selected, mode_reason, mode_info = _resolve_auto_mode(config)
    _mem_entries = memory_mod.read_memory(memory_mod.memory_path(config.run_dir))
    memory_mode_stats: dict[str, Any] = {}
    for _e in _mem_entries:
        _m = str(_e.get("mode") or "unknown")
        memory_mode_stats.setdefault(_m, {"total": 0, "pass": 0})
        memory_mode_stats[_m]["total"] += 1
        if _e.get("outcome") == "PASS":
            memory_mode_stats[_m]["pass"] += 1
    for _v in memory_mode_stats.values():
        _v["pass_rate"] = round(_v["pass"] / _v["total"], 4) if _v["total"] else 0.0

    effective_limits = dict(config.limits)
    effective_review = dict(config.review)
    effective_plan_cfg = dict(config.plan)
    effective_bon = dict(config.best_of_n)
    if mode_selected == "single":
        effective_limits["max_rounds"] = 1
        effective_review["enabled"] = False
        effective_plan_cfg["enabled"] = False
        effective_bon["enabled"] = False
    elif mode_selected == "council_loop":
        effective_plan_cfg["enabled"] = True

    config = Config(
        **{
            **config.__dict__,
            "mode": mode_selected,
            "limits": effective_limits,
            "review": effective_review,
            "plan": effective_plan_cfg,
            "best_of_n": effective_bon,
        }
    )
    limits = config.limits
    max_rounds = int(limits["max_rounds"])
    timeout = float(limits["timeout_seconds"])
    build_timeout = float(config.builder.get("timeout_seconds", timeout))
    if dry_run:
        build_timeout = 0.0

    plan: dict[str, Any] | None = None
    plan_cfg = config.plan or {}
    if plan_cfg.get("enabled") and not dry_run:
        package = plan_adapter.build_package(
            task=config.task,
            criteria=review_adapter._criteria(config),
            mode=config.mode,
        )
        raw_plan = plan_adapter.run_plan(
            plan_cfg.get("adapter", ""),
            package,
            timeout_seconds=float(plan_cfg.get("timeout_seconds", timeout)),
        )
        plan = normalize_plan(raw_plan)
        store.write_plan(plan)

    # Best-of-N (opt-in): tenta N vezes e escolhe vencedor por oráculo determinístico.
    bon = config.best_of_n or {}
    if bon.get("enabled") and int(bon.get("n", 1)) > 1 and not dry_run:
        n_requested = int(bon.get("n", 1))
        n = min(n_requested, int(bon.get("max_attempts", n_requested)))
        attempts: list[dict[str, Any]] = []
        best_store: RunStore | None = None
        best_decision: dict[str, Any] | None = None
        best_score: tuple | None = None
        total_spent = float(config.cost.get("spent_usd", 0.0))
        isolation_mode = str(
            bon.get("isolation") or ("copy" if bon.get("isolated_workdir") else "none")
        )
        for i in range(1, n + 1):
            attempt_store = RunStore(store.path / "attempts", f"attempt-{i}")
            attempt_repo = repo
            workdir_path = None
            iso_info: dict[str, Any] = {"mode": isolation_mode, "error": None, "cleanup": None}
            try:
                if isolation_mode != "none":
                    workdir_path = attempt_store.path / "workdir"
                    attempt_repo_res, iso_info = _prepare_isolation(
                        repo, workdir_path, isolation_mode
                    )
                    if attempt_repo_res is None:
                        dec_i = {
                            "outcome": "ESCALATE",
                            "reason_code": "ISOLATION_FAILED",
                            "round": 0,
                            "terminal": True,
                        }
                        attempt_store.write_verify(
                            {"passed": False, "checks": [], "isolation": iso_info}
                        )
                        attempt_store.write_decision(dec_i)
                        ver_i = read_json(attempt_store.path / "verify.json") or {}
                        score_i = _attempt_score(dec_i, ver_i)
                        attempts.append(
                            {
                                "attempt": i,
                                "run_id": attempt_store.run_id,
                                "outcome": dec_i.get("outcome"),
                                "reason_code": dec_i.get("reason_code"),
                                "rounds": dec_i.get("round"),
                                "passed": ver_i.get("passed"),
                                "score": list(score_i),
                                "path": str(attempt_store.path),
                                "isolation": isolation_mode,
                                "isolated_workdir": isolation_mode != "none",
                                "workdir": str(workdir_path) if workdir_path else None,
                                "cleanup": "not-created",
                                "isolation_error": iso_info.get("error"),
                            }
                        )
                        if best_score is None or score_i > best_score:
                            best_score, best_store, best_decision = (score_i, attempt_store, dec_i)
                        continue
                    attempt_repo = attempt_repo_res
                    workdir_path = attempt_repo_res

                # cada tentativa é um run independente; custo acumulado determinístico
                attempt_cfg = Config(
                    **{
                        **config.__dict__,
                        "repo": str(attempt_repo),
                        "base_dir": (
                            str(attempt_repo) if isolation_mode != "none" else config.base_dir
                        ),
                        "run_dir": str(store.path / "attempts"),
                        "plan": {**(config.plan or {}), "enabled": False},
                        "best_of_n": {"enabled": False, "n": 1, "max_attempts": 1},
                        "cost": {
                            "spent_usd": total_spent,
                            "per_round_usd": float(config.cost.get("per_round_usd", 0.0)),
                            "command": config.cost.get("command"),
                        },
                    }
                )
                code_i, dec_i = execute(attempt_cfg, attempt_store, dry_run=False)
                ver_i = read_json(attempt_store.path / "verify.json") or {}
                score_i = _attempt_score(dec_i, ver_i)
                attempts.append(
                    {
                        "attempt": i,
                        "run_id": attempt_store.run_id,
                        "outcome": dec_i.get("outcome"),
                        "reason_code": dec_i.get("reason_code"),
                        "rounds": dec_i.get("round"),
                        "passed": ver_i.get("passed"),
                        "score": list(score_i),
                        "path": str(attempt_store.path),
                        "isolation": isolation_mode,
                        "isolated_workdir": isolation_mode != "none",
                        "workdir": str(workdir_path) if workdir_path else None,
                        "cleanup": iso_info.get("cleanup"),
                        "isolation_error": iso_info.get("error"),
                    }
                )
                total_spent = float(config.cost.get("spent_usd", 0.0)) + float(
                    config.cost.get("per_round_usd", 0.0)
                ) * sum(int(a.get("rounds") or 0) for a in attempts)
                if best_score is None or score_i > best_score:
                    best_score, best_store, best_decision = (score_i, attempt_store, dec_i)
            finally:
                _cleanup_isolation(
                    repo, workdir_path if isolation_mode != "none" else None, iso_info
                )
                if attempts and attempts[-1].get("attempt") == i:
                    attempts[-1]["cleanup_done"] = True
            # orçamento global: se estourar, parar tentativas
            if total_spent >= float(config.limits.get("budget_usd", float("inf"))):
                break

        assert best_store is not None and best_decision is not None
        bon_meta = _write_best_of_n_summary(
            store,
            attempts,
            {"attempt": next(a["attempt"] for a in attempts if a["run_id"] == best_store.run_id)},
            config,
        )
        # top-level artifacts: copiar/espelhar vencedor e registrar best_of_n
        for name in (
            "task.md",
            "changes.patch",
            "verify.json",
            "summary.md",
            "plan.json",
            "self_eval.json",
            "lanes.json",
            "approval.json",
        ):
            src = best_store.path / name
            if src.exists():
                (store.path / name).write_text(src.read_text(encoding="utf-8"), encoding="utf-8")
        # copiar reviews do vencedor (latest + history)
        src_reviews = best_store.path / "reviews"
        if src_reviews.exists():
            dst_reviews = store.path / "reviews"
            for p in src_reviews.rglob("*"):
                if p.is_file():
                    rel = p.relative_to(src_reviews)
                    dst = dst_reviews / rel
                    dst.parent.mkdir(parents=True, exist_ok=True)
                    dst.write_text(p.read_text(encoding="utf-8"), encoding="utf-8")
        src_rounds = best_store.path / "rounds"
        if src_rounds.exists():
            dst_rounds = store.path / "rounds"
            for p in src_rounds.rglob("*"):
                if p.is_file():
                    rel = p.relative_to(src_rounds)
                    dst = dst_rounds / rel
                    dst.parent.mkdir(parents=True, exist_ok=True)
                    dst.write_text(p.read_text(encoding="utf-8"), encoding="utf-8")

        top_decision = dict(best_decision)
        top_decision["run_id"] = store.run_id
        top_decision["mode"] = config.mode
        top_decision["mode_requested"] = requested_mode
        top_decision["mode_selected"] = mode_selected
        top_decision["mode_reason"] = mode_reason
        top_decision["best_of_n"] = bon_meta
        store.write_decision(top_decision)
        # summary: append best-of-n section
        summary = (
            (store.path / "summary.md").read_text(encoding="utf-8")
            if (store.path / "summary.md").exists()
            else "# Summary\n\n"
        )
        lines = [
            "\n## Best-of-N",
            f"- Vencedor: attempt-{bon_meta['winner_attempt']}",
            f"- Oráculo: {bon_meta['oracle']}",
            f"- Tentativas: {len(attempts)}",
            "",
        ]
        for a in attempts:
            lines.append(
                f"- attempt-{a['attempt']}: {a['outcome']} ({a['reason_code']}) "
                f"rounds={a['rounds']} passed={a['passed']}"
            )
        lines.append("")
        store.write_summary(summary.rstrip() + "\n" + "\n".join(lines))
        return EXIT_CODES.get(top_decision["outcome"], 3), top_decision

    last: dict[str, Any] | None = None
    used = 0
    feedback = ""
    started = time.monotonic()
    check_history: list[dict[str, bool]] = []
    while used < max_rounds:
        round_started_at = datetime.now(UTC).isoformat()
        round_started_mono = time.monotonic()
        if dry_run:
            patch, changed, excerpt, build_code = DRY_RUN_PATCH, [], "[dry-run]", None
        elif not builder_cmd:
            patch, changed, excerpt, build_code = BUILDER_STUB, [], "[stub]", None
        else:
            command = builder_cmd if used == 0 else fix_cmd
            result = builder_mod.run_builder(
                command,
                repo,
                feedback=feedback,
                round_number=used + 1,
                timeout_seconds=build_timeout,
            )
            patch = result.patch or "# Nenhuma mudança detectada pelo git nesta rodada.\n"
            changed, excerpt, build_code = result.files, result.excerpt, result.exit_code
        store.write_changes(patch, round_number=used + 1)

        # Escopo: diff real vs. allowlist/limite. Violação é ESCALATE com evidência.
        report = scope_mod.check(
            changed,
            paths=config.scope.get("paths", []),
            max_files=config.scope.get("max_files"),
        )
        scope_info: dict[str, Any] = {
            "checked": bool(changed),
            "files": report.files,
            "outside": report.outside,
            "violation": report.violation,
            "reason": report.reason,
        }

        checks: list[Any] = list(config.verify.get("commands", []))
        extra = hkit_check(config)
        if extra:
            checks.append(extra)
        verify = run_commands(
            checks,
            run_id=store.run_id,
            round_number=used + 1,
            timeout_seconds=timeout,
            dry_run=dry_run,
            cwd=str(repo) if repo.is_dir() else None,
        )
        verify["scope"] = scope_info
        if build_code is not None:
            verify["builder"] = {
                "command": builder_cmd if used == 0 else fix_cmd,
                "exit_code": build_code,
                "excerpt": excerpt,
            }
        round_number = used + 1
        store.write_verify(verify, round_number=round_number)

        review_cfg = config.review or {}
        reviews: list[dict[str, Any]] = []
        if review_cfg.get("enabled") and not dry_run:
            package = review_adapter.build_package(
                task=config.task,
                diff=patch,
                verify=verify,
                criteria=review_adapter._criteria(config),
            )
            for reviewer in review_cfg.get("reviewers", []):
                raw = review_adapter.run_reviewer(
                    review_cfg.get("adapter", ""),
                    reviewer,
                    package,
                    timeout_seconds=float(review_cfg.get("timeout_seconds", timeout)),
                )
                review = normalize_review(raw, reviewer)
                store.write_review(reviewer, review, round_number=round_number)
                reviews.append(review)

        used = round_number

        elapsed = time.monotonic() - started
        cost_info = _resolve_cost(config, used, cwd=repo if repo.is_dir() else None)
        store.write_cost(cost_info)
        spent_usd = float(cost_info.get("spent_usd") or 0.0)
        if cost_info.get("error"):
            d = Decision("STOP", "COST_COMMAND_FAILED", True)
        else:
            d = from_verify(
                {**verify, "scope_violation": report.violation},
                rounds_used=used,
                limits={
                    **limits,
                    "elapsed_seconds": elapsed,
                    "spent_usd": spent_usd,
                },
            )
        review_meta: dict[str, Any] | None = None
        if reviews:
            d, review_meta = apply_reviews(d, reviews, review_cfg.get("reviewers", []))

        # Governança/políticas (fail-closed, auditável)
        policies = config.policies or {}
        critical_findings = 0
        for r in reviews:
            for f in r.get("findings", []) if isinstance(r, dict) else []:
                if isinstance(f, dict) and f.get("severity") == "critical":
                    critical_findings += 1
        max_crit = policies.get("max_critical_findings")
        if (
            max_crit is not None
            and critical_findings > int(max_crit)
            and d.outcome in ("PASS", "FIX")
        ):
            d = Decision("ESCALATE", "POLICY_CRITICAL_FINDINGS", True)
        if (
            policies.get("require_clean_scope", True)
            and scope_info.get("violation")
            and d.outcome in ("PASS", "FIX")
        ):
            d = Decision("ESCALATE", "SCOPE_VIOLATION", True)

        lanes = _build_lanes(config, changed)
        if lanes is not None:
            store.write_lanes(lanes)
            if (not lanes.get("ownership_ok", True)) and d.outcome in ("PASS", "FIX"):
                d = Decision("ESCALATE", "LANE_OWNERSHIP_VIOLATION", True)

        last = _decision_artifact(
            d,
            store.run_id,
            used,
            scope=scope_info,
            review=review_meta,
            mode=config.mode,
            plan=plan,
            mode_requested=requested_mode,
            mode_selected=mode_selected,
            mode_reason=mode_reason,
            lanes=lanes,
        )
        last["policies"] = {
            "require_clean_scope": bool(policies.get("require_clean_scope", True)),
            "max_critical_findings": max_crit,
            "auto_merge": False,
            "sensitive_action_required": d.outcome in {"ESCALATE", "STOP"},
        }
        last["timing"] = {
            "started_at": round_started_at,
            "ended_at": datetime.now(UTC).isoformat(),
            "duration_seconds": round(time.monotonic() - round_started_mono, 6),
        }
        store.write_decision(last, round_number=used)
        current_checks = {
            str(c.get("name") or c.get("command")): bool(c.get("passed"))
            for c in verify.get("checks", [])
            if isinstance(c, dict)
        }
        flaky_checks: list[dict[str, Any]] = []
        for name, passed in current_checks.items():
            prior = [h[name] for h in check_history if name in h]
            if prior and any(p != passed for p in prior):
                flaky_checks.append(
                    {
                        "name": name,
                        "current_passed": passed,
                        "previous_passed": prior[-1],
                        "history": prior + [passed],
                    }
                )
        check_history.append(current_checks)

        recent_reasons = [
            str(e.get("reason_code")) for e in _mem_entries[-5:] if e.get("reason_code")
        ]
        se = evaluate(
            run_id=store.run_id,
            round_number=used,
            verify=verify,
            decision=last,
            reviews=reviews,
            spent_usd=spent_usd,
            mode=config.mode,
            memory_mode_stats=memory_mode_stats,
            memory_recent_reasons=recent_reasons,
            flaky_checks=flaky_checks,
        )
        store.write_self_eval(se, round_number=used)
        if last.get("policies", {}).get("sensitive_action_required") or se.get("policies", {}).get(
            "sensitive_action_required"
        ):
            store.write_approval(
                {
                    "schema_version": 1,
                    "run_id": store.run_id,
                    "round": used,
                    "outcome": last.get("outcome"),
                    "reason_code": last.get("reason_code"),
                    "mode": config.mode,
                    "required": True,
                    "status": "pending",
                    "requires_human_approval": True,
                    "auto_merge": False,
                    "sensitive_action_required": True,
                    "reasons": se.get("risk_signals", []),
                    "why": se.get("risk_signals", []),
                    "recommendation": se.get("recommendation"),
                    "actor": None,
                    "note": None,
                    "updated_at": None,
                    "artifacts": {
                        "decision": "decision.json",
                        "self_eval": "self_eval.json",
                        "summary": "summary.md",
                        "rounds": f"rounds/round-{used}/",
                    },
                }
            )
        if d.terminal:
            break
        failed = [c for c in verify["checks"] if not c["passed"]]
        failed_feedback = _feedback(failed) if failed else ""
        review_text = "\n".join(review_feedback(reviews))
        feedback = "\n\n".join([x for x in [failed_feedback, review_text] if x.strip()])

    assert last is not None  # max_rounds > 0 é validado em config.load
    store.write_summary(
        _summary(
            config,
            store,
            last,
            used=used,
            elapsed=time.monotonic() - started,
            spent_usd=injected_usd + per_round_usd * used,
        )
    )
    return EXIT_CODES.get(last["outcome"], 3), last
