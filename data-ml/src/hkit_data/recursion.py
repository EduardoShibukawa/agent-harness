"""SPEC-H03 Part 2 — offline, opt-in recursive optimizer: Propose -> Probe -> Compose.

``hkit-harness2`` mines high-pain Gold cases, proposes bounded INV/DOM candidates,
probes them in disposable worktrees, composes an evidence-backed winner, and keeps
it only on a strict, Judge-free improvement. All accounting goes through Ledger.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections.abc import Callable, Collection, Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from hkit_data import surface, worktree_probe
from hkit_data.dream import resolve_gold_path
from hkit_data.evidence import Pool, build_context
from hkit_data.surface import SurfaceSpec
from hkit_data.worktree_probe import Config, ConfigError, ProbeResult

KEEP_BASE = "KEEP_BASE"
DIMS = ("INV", "DOM")
INV_SURFACES = (SurfaceSpec.TEMPLATES, SurfaceSpec.ROUTING_WORKER_PATCH)
DOM_SURFACES = (SurfaceSpec.SKILLS_AGENT_GUIDANCE, SurfaceSpec.PROJECT_SKILLS)
OPTIONAL_INV = SurfaceSpec.VERIFY_RULES_PROPOSED
ALL_SURFACES = tuple(SurfaceSpec)
_RUN_RE = re.compile(r"run[-_ ]?[a-z0-9]+", re.I)

ProposerFn = Callable[[str, Path, Path, str], str | None]
ProbeFn = Callable[..., ProbeResult]
ComposerFn = Callable[[Path, Path, Sequence[Pool]], None]


@dataclass
class Ledger:
    """Per-task accounting for rollouts (R) and improver/composer sessions (P)."""

    config: Config
    task_id: str = ""
    r: int = 0
    p: int = 0
    retries: int = 0
    active_tokens: int = 0
    usd: float = 0.0
    wall_s: float = 0.0
    events: list[dict[str, Any]] = field(default_factory=list)
    aborted: str = ""

    @property
    def r_cap(self) -> int:
        return 4 * self.config.k

    @property
    def p_cap(self) -> int:
        return 3 * self.config.k + self.retries

    def _add(self, kind: str, label: str, status: str, cost: tuple) -> None:
        tokens, usd, wall_s = (int(cost[0] or 0), float(cost[1] or 0.0), float(cost[2] or 0.0))
        self.active_tokens += tokens
        self.usd += usd
        self.wall_s += wall_s
        self.events.append((kind, label, status, tokens, usd, wall_s))

    def rollout(self, result: ProbeResult, label: str = "") -> None:
        self.r += 1
        ok = result.verify_ok and not result.tampered
        cost = (result.active_tokens, result.cost_usd, result.wall_s)
        self._add("R", label, "ok" if ok else "fail", cost)

    def session(self, *, label="", active_tokens=0, usd=0.0, wall_s=0.0, retry=False) -> None:
        self.p += 1
        if retry:
            self.retries += 1
        self._add("P", label, "ok", (active_tokens, usd, wall_s))

    def can_schedule(self, *, active_tokens: int = 0, usd: float = 0.0) -> bool:
        """Both cycle budgets must accommodate the next unit of work."""
        return (
            self.active_tokens + int(active_tokens) <= self.config.max_tokens_per_cycle
            and self.usd + float(usd) <= self.config.max_usd_per_cycle + 1e-9
        )

    def budget_ok(self) -> bool:
        return self.can_schedule()

    def summary(self) -> dict[str, Any]:
        return dict(
            rollouts=self.r,
            sessions=self.p,
            retries=self.retries,
            active_tokens=self.active_tokens,
            usd=round(self.usd, 6),
            aborted=self.aborted,
        )


def _parse_args(argv: Sequence[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="hkit-harness2")
    parser.add_argument("--repo", required=True)
    parser.add_argument("--gold")
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--format", choices=("json",), default="json")
    return parser.parse_args(argv)


def _emit(payload: dict[str, Any]) -> None:
    print(json.dumps(payload, sort_keys=True))


def main(argv: Sequence[str] | None = None) -> int:
    args_list = list(sys.argv[1:] if argv is None else argv)
    if args_list and args_list[0] in ("daily-mine", "weekly-calibrate"):
        from hkit_data import calibrate

        return calibrate.main(args_list)
    args = _parse_args(argv)
    try:
        config = worktree_probe.validate_harness2_config(args.repo)
    except ConfigError as exc:
        print(f"hkit-harness2: {exc}", file=sys.stderr)
        return 2
    if config is None or not config.enabled:
        _emit({"status": "disabled", "spent_usd": 0.0, "active_tokens": 0})
        return 0
    result = run_cycle(args.repo, config, gold=args.gold, dry_run=args.dry_run)
    _emit(result)
    return 2 if result.get("status") == "error" else 0


def select_pain_cases(
    *,
    repo: str | Path | None = None,
    gold: str | Path | None = None,
    top_n: int = 5,
    min_pain_score: int = 0,
    cases: Sequence[Mapping[str, Any]] | None = None,
) -> list[dict[str, Any]]:
    """Rank Gold pain cases with an INTEGER threshold (never the legacy 0.3 float)."""
    if cases is not None:
        return [dict(case) for case in cases]
    path = (
        Path(gold)
        if gold is not None
        else (resolve_gold_path(Path(repo)) if repo is not None else None)
    )
    if path is None or not path.is_file():
        raise FileNotFoundError(f"gold session_signals.parquet missing: {path}")
    import duckdb

    threshold = int(min_pain_score)
    where = f"WHERE CAST(pain_score AS BIGINT) >= {threshold}" if threshold > 0 else ""
    query = (
        "SELECT record_id, title, pain_score "
        f'FROM "{path.as_posix()}" {where} '
        f"ORDER BY pain_score DESC, record_id ASC LIMIT {int(top_n)}"
    )
    con = duckdb.connect()
    try:
        rows = con.execute(query).fetchall()
    finally:
        con.close()
    return [
        dict(case_id=str(rid), input=title or "", pain_score=float(pain or 0))
        for rid, title, pain in rows
    ]


def _notes_ok(notes: str, case_id: str) -> bool:
    """Notes must cite a run_id or trajectory moment unless candidates KEEP_BASE."""
    text = (notes or "").strip()
    return bool(text) and bool(
        _RUN_RE.search(text) or "trajectory" in text.lower() or case_id in text
    )


def _read_merged_tree(root: Path) -> dict[str, str]:
    tree: dict[str, str] = {}
    for spec in ALL_SURFACES:
        tree.update(surface.read_tree(spec, root))
    return tree


def _stage_candidate_dir(root: Path, dest: Path) -> None:
    """Map recorded surface files to the flat layout ``run_probe`` expects."""
    tree = _read_merged_tree(root)
    mapping = {
        "templates/worker_brief.md": "worker_brief.md",
        "routing_patch.yaml": "routing_patch.yaml",
        "skills/orchestrate/SKILL.md": "skills/orchestrate/SKILL.md",
        "skills/reflect/SKILL.md": "skills/reflect/SKILL.md",
    }
    for rel, text in tree.items():
        target = dest / mapping.get(rel, rel)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")


def _default_proposer(dim: str, context_dir: Path, versions_dir: Path, retry_err: str) -> str:
    """Opt-in safe default: propose nothing (KEEP_BASE)."""
    return ""


def _default_composer(context_dir: Path, versions_dir: Path, pools: Sequence[Pool]) -> None:
    """Default composer: keep every non-empty pool tree under ``versions/composed/``."""
    dest = versions_dir / "composed"
    for pool in pools:
        if pool.tree:
            surface.write_tree(pool.surface, pool.tree, dest)


def _validate_candidate(
    spec: SurfaceSpec,
    tree: Mapping[str, str],
    base_tree: Mapping[str, str],
    config: Config,
    base_harness_yaml: str | None,
    free_only_models: Collection[str] | None,
) -> list[str]:
    return surface.validate_tree(
        spec,
        tree,
        base_tree,
        require_budget_neutral=spec is SurfaceSpec.TEMPLATES,
        always_on_max=config.always_on_max,
        max_skill_lines=config.max_skill_lines,
        base_harness_yaml=base_harness_yaml,
        free_only_models=free_only_models,
    )


def _run_propose_stage(
    *,
    dim: str,
    case_id: str,
    context_dir: Path,
    versions_dir: Path,
    config: Config,
    surfaces: Sequence[SurfaceSpec],
    base_tree: Mapping[str, str],
    ledger: Ledger,
    proposer_fn: ProposerFn,
    base_harness_yaml: str | None = None,
    free_only_models: Collection[str] | None = None,
) -> list[Pool]:
    """Propose once for a dimension; validate every allowed surface, retry once."""
    pools: list[Pool] = []
    retry_err = ""
    notes = ""
    for attempt in range(2):
        # The proposer receives only dim/context/versions and writes strictly under
        # versions/<label>/; it cannot see (or escape toward) protected repo paths.
        notes = proposer_fn(dim, context_dir, versions_dir, retry_err) or ""
        ledger.session(label=f"{dim}:propose", retry=attempt > 0)
        all_violations: list[str] = []
        built: list[tuple[SurfaceSpec, dict[str, str]]] = []
        for spec in surfaces:
            tree = surface.read_tree(spec, versions_dir / spec.value)
            violations = _validate_candidate(
                spec, tree, base_tree, config, base_harness_yaml, free_only_models
            )
            if not violations and tree and not _notes_ok(notes, case_id):
                violations = [f"{spec.value}: notes must cite run_id/trajectory moment"]
            if violations:
                all_violations.extend(f"{spec.value}: {v}" for v in violations)
            built.append((spec, tree))
        if not all_violations:
            for spec, tree in built:
                if tree:
                    pools.append(Pool(label=spec.value, surface=spec, tree=dict(tree)))
            return pools
        # Exact error prose fed back to the proposer on the single retry.
        retry_err = "; ".join(all_violations)
    # Second failure: fall back to base / KEEP_BASE, never an invalid candidate.
    return []


def _out(case_id: str, decision: str, reason: str, ledger: Ledger) -> dict[str, Any]:
    return dict(case_id=case_id, decision=decision, reason=reason, **ledger.summary())


def _abort(case_id: str, decision: str, ledger: Ledger) -> dict[str, Any]:
    reason = "max_tokens_per_cycle/max_usd_per_cycle exhausted"
    ledger.aborted = reason
    return _out(case_id, decision, reason, ledger)


def accept_composition(
    base: ProbeResult,
    composed: ProbeResult,
    *,
    composed_tree: Mapping[str, str] | None = None,
    base_harness_yaml: str | Mapping[str, Any] | None = None,
    free_only_models: Collection[str] | None = None,
) -> tuple[bool, str]:
    """Judge-free gate: strict improvement, cost-neutral, tier-neutral, untampered."""
    if composed.tampered:
        return False, "reject: composed worktree tampered"
    if not composed.verify_ok:
        why = "regressed past Degrau 0" if base.verify_ok else "failed to flip base to PASS"
        return False, f"reject: composed {why}"
    if composed.cost_usd > base.cost_usd:
        return False, "reject: composed cost regression"
    patch = (composed_tree or {}).get("routing_patch.yaml")
    if patch is not None:
        violations = surface.validate_routing_patch(patch, base_harness_yaml, free_only_models)
        if violations:
            return False, "reject: " + "; ".join(violations)
    tokens_better = composed.active_tokens < base.active_tokens
    tokens_not_worse = composed.active_tokens <= base.active_tokens
    stability_better = composed.compactions < base.compactions or (
        base.loop_warned and not composed.loop_warned
    )
    if not (tokens_better or (tokens_not_worse and stability_better)):
        return False, KEEP_BASE
    return True, "accept: strict improvement"


def run_task_recursion(
    *,
    repo: Path,
    case: Mapping[str, Any],
    config: Config,
    ledger: Ledger,
    cases_root: Path,
    proposer_fn: ProposerFn,
    probe_fn: ProbeFn,
    composer_fn: ComposerFn,
    base_probe: ProbeResult | None = None,
    dry_run: bool = False,
) -> dict[str, Any]:
    """One full Propose -> Probe -> Compose -> confirm loop for a single case."""
    case_id = str(case.get("case_id", "case"))
    cycle_id = cases_root.parent.name
    root = cases_root / case_id
    context_dir = root / "context"
    versions_dir = root / "versions"
    versions_dir.mkdir(parents=True, exist_ok=True)
    decision = KEEP_BASE
    reason = "no candidate proposed"
    composed: ProbeResult | None = None
    composed_tree: dict[str, str] = {}
    base_tree = _read_merged_tree(repo)
    base_harness = repo / "harness.yaml"
    base_harness_yaml = base_harness.read_text(encoding="utf-8") if base_harness.is_file() else None

    base = base_probe
    if base is None:
        if not dry_run and ledger.can_schedule() and ledger.r < ledger.r_cap:
            base = probe_fn(
                repo=repo,
                cycle_id=cycle_id,
                label=KEEP_BASE,
                command=["true"],
                diff=False,
                config=config,
            )
        else:
            base = ProbeResult(verify_ok=True)
        ledger.rollout(base, KEEP_BASE)
    if not ledger.budget_ok():
        return _abort(case_id, decision, ledger)

    editable = set(config.editable_surface)
    plan = {
        "INV": [s for s in INV_SURFACES if s.value in editable],
        "DOM": [s for s in DOM_SURFACES if s.value in editable],
    }
    if OPTIONAL_INV.value in editable:
        plan["INV"].append(OPTIONAL_INV)
    pools: list[Pool] = []
    for dim in DIMS:
        if not ledger.budget_ok() or ledger.p >= ledger.p_cap:
            break
        pools.extend(
            _run_propose_stage(
                dim=dim,
                case_id=case_id,
                context_dir=context_dir,
                versions_dir=versions_dir,
                config=config,
                surfaces=plan[dim],
                base_tree=base_tree,
                ledger=ledger,
                proposer_fn=proposer_fn,
                base_harness_yaml=base_harness_yaml,
            )
        )
    if not ledger.budget_ok():
        return _abort(case_id, decision, ledger)

    if pools and not dry_run:
        build_context(
            context_dir,
            task=case.get("input") or case_id,
            baseline_dir=repo,
            pools=pools,
        )
        ledger.session(label="compose")
        composer_fn(context_dir, versions_dir, pools)
        composed_dir = versions_dir / "composed"
        composed_tree = _read_merged_tree(composed_dir)
        candidate_dir = root / "composed-candidate"
        _stage_candidate_dir(composed_dir, candidate_dir)
        composed = probe_fn(
            repo=repo,
            cycle_id=cycle_id,
            label="composed",
            command=["true"],
            candidate_dir=candidate_dir,
            diff=True,
            config=config,
        )
        ledger.rollout(composed, "composed")
        ok, reason = accept_composition(
            base,
            composed,
            composed_tree=composed_tree,
            base_harness_yaml=base_harness_yaml,
        )
        decision = "composed" if ok else KEEP_BASE
    outcome = _out(case_id, decision, reason, ledger)
    if decision == "composed" and composed is not None:
        outcome.update(
            receipt_hash=composed.receipt_hash,
            run_id=composed.run_id,
            surface_tree=composed_tree,
        )
    return outcome


def run_cycle(
    repo: str | Path,
    config: Config,
    *,
    gold: str | Path | None = None,
    cycle_id: str = "cycle",
    cases: Sequence[Mapping[str, Any]] | None = None,
    proposer_fn: ProposerFn | None = None,
    probe_fn: ProbeFn | None = None,
    composer_fn: ComposerFn | None = None,
    dry_run: bool = False,
    top_n: int | None = None,
    min_pain_score: int = 0,
) -> dict[str, Any]:
    root = Path(repo)
    cases_root = root / ".storage" / "harness" / "cycles" / cycle_id
    selected = select_pain_cases(
        repo=root,
        gold=gold,
        top_n=top_n or max(1, config.max_cases_per_cycle),
        min_pain_score=min_pain_score,
        cases=cases,
    )
    proposer = proposer_fn or _default_proposer
    probe = probe_fn or worktree_probe.run_probe
    composer = composer_fn or _default_composer
    results: list[dict[str, Any]] = []
    aborted = ""
    for case in selected[: config.max_cases_per_cycle]:
        ledger = Ledger(config, task_id=str(case.get("case_id", "case")))
        outcome = run_task_recursion(
            repo=root,
            case=case,
            config=config,
            ledger=ledger,
            cases_root=cases_root,
            proposer_fn=proposer,
            probe_fn=probe,
            composer_fn=composer,
            dry_run=dry_run,
        )
        results.append(outcome)
        if outcome.get("aborted"):
            aborted = outcome["aborted"]
            break
    spent = round(sum(float(r.get("usd", 0.0)) for r in results), 6)
    tokens = sum(int(r.get("active_tokens", 0)) for r in results)
    status = "error" if aborted else "completed"
    top: dict[str, Any] = {
        "status": status,
        "cycle_id": cycle_id,
        "cases": results,
        "spent_usd": spent,
        "active_tokens": tokens,
        **({"aborted": aborted} if aborted else {}),
    }
    provenance = next((r for r in results if "receipt_hash" in r or "run_id" in r), None)
    if provenance:
        for key in ("receipt_hash", "run_id", "surface_tree"):
            if key in provenance:
                top[key] = provenance[key]
    return top


if __name__ == "__main__":  # pragma: no cover
    raise SystemExit(main())
