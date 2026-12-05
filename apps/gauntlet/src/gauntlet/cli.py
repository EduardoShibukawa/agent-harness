"""Shell CLI (argparse): run / status / report sobre artefatos reais."""

from __future__ import annotations

import argparse
import json
import sys
from dataclasses import replace
from pathlib import Path

from . import __version__
from . import memory as memory_mod
from .config import Config, ConfigError, load
from .loop import execute
from .store import (
    APPROVAL_JSON,
    COST_JSON,
    DECISION_JSON,
    LANES_JSON,
    PLAN_JSON,
    SELF_EVAL_JSON,
    SUMMARY_MD,
    VERIFY_JSON,
    RunStore,
    list_runs,
    read_json,
    read_rounds,
)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="gauntlet", description="Gauntlet MVP-1")
    parser.add_argument("--version", action="version", version=f"gauntlet {__version__}")
    sub = parser.add_subparsers(dest="command", required=True)

    run = sub.add_parser("run", help="executa um run do loop build->verify->decide")
    run.add_argument("--config", default="gauntlet.yaml")
    run.add_argument("--task")
    run.add_argument("--from-file", dest="task_file")
    run.add_argument("--run-id")
    run.add_argument("--dry-run", action="store_true")

    status = sub.add_parser("status", help="lista runs e seus desfechos")
    status.add_argument("--run-dir", default=".storage/gauntlet/runs")
    status.add_argument("--run-id")
    status.add_argument("--json", action="store_true")
    status.add_argument("--fail-on-pending-approval", action="store_true")

    report = sub.add_parser("report", help="renderiza o summary de um run")
    report.add_argument("--run-dir", default=".storage/gauntlet/runs")
    report.add_argument("--run-id", required=True)
    report.add_argument("--format", choices=["md", "json", "github"], default="md")
    report.add_argument("--round", type=int, default=None)
    report.add_argument("--out")
    report.add_argument("--fail-on-pending-approval", action="store_true")

    memory = sub.add_parser("memory", help="mostra agregados do ledger de runs")
    memory.add_argument("--run-dir", default=".storage/gauntlet/runs")
    memory.add_argument("--memory-file", default=None)
    memory.add_argument("--json", action="store_true")

    replay = sub.add_parser("replay", help="mostra timeline por rodada de um run")
    replay.add_argument("--run-dir", default=".storage/gauntlet/runs")
    replay.add_argument("--run-id", required=True)
    replay.add_argument("--json", action="store_true")
    replay.add_argument("--fail-on-pending-approval", action="store_true")

    for name, help_text in (
        ("approve", "registra aprovação humana para um run"),
        ("reject", "registra rejeição humana para um run"),
    ):
        p = sub.add_parser(name, help=help_text)
        p.add_argument("--run-dir", default=".storage/gauntlet/runs")
        p.add_argument("--run-id", required=True)
        p.add_argument("--actor", default=None)
        p.add_argument("--note", default=None)
        p.add_argument("--json", action="store_true")
    return parser


def _apply_task_overrides(config: Config, args: argparse.Namespace) -> Config:
    if args.task and args.task_file:
        raise ConfigError("--task e --from-file sao exclusivos")
    if args.task:
        return replace(config, task=args.task)
    if args.task_file:
        try:
            return replace(config, task=Path(args.task_file).read_text(encoding="utf-8"))
        except OSError as exc:
            raise ConfigError(f"--from-file invalido: {exc}") from exc
    return config


def _cmd_run(args: argparse.Namespace) -> int:
    config = _apply_task_overrides(load(args.config), args)
    store = RunStore(config.run_dir, args.run_id)
    exit_code, decision = execute(config, store, dry_run=args.dry_run)
    try:
        spent_usd = float(config.cost.get("spent_usd", 0.0)) + float(
            config.cost.get("per_round_usd", 0.0)
        ) * int(decision.get("round") or 0)
        memory_mod.record_run(
            run_dir=config.run_dir,
            memory_file=getattr(args, "memory_file", None),
            config=config,
            decision=decision,
            self_eval=read_json(store.path / SELF_EVAL_JSON),
            spent_usd=spent_usd,
        )
    except Exception as exc:  # memória é auxiliar; não altera resultado do run
        print(f"gauntlet: aviso: memoria nao gravada: {exc}", file=sys.stderr)
    print(
        f"gauntlet run {store.run_id}: {decision['outcome']} "
        f"({decision['reason_code']}) -> {store.path}"
    )
    return exit_code


def _cmd_status(args: argparse.Namespace) -> int:
    runs = list_runs(args.run_dir, args.run_id)
    if args.json:
        print(json.dumps(runs, indent=2, ensure_ascii=False))
    elif not runs:
        print("gauntlet status: nenhum run encontrado")
    else:
        print(
            f"{'RUN ID':<22} {'MODE':<12} {'OUTCOME':<10} {'REASON':<18} "
            f"{'RND':<4} {'SCORE':<7} APPROVAL"
        )
        for run in runs:
            score = run.get("self_eval_score")
            score_s = "-" if score is None else str(score)
            approval_s = run.get("approval_status") or "-"
            print(
                f"{run['run_id']:<22} {str(run.get('mode') or '-'): <12} {str(run['outcome']):<10} "
                f"{str(run['reason_code']):<18} {str(run['round']):<4} {score_s:<7} {approval_s}"
            )
    if getattr(args, "fail_on_pending_approval", False):
        for run in runs:
            required = bool(run.get("approval_required"))
            status = str(run.get("approval_status") or "pending")
            if required and status in {"pending", "rejected"}:
                print(
                    f"gauntlet: approval gate failed for {run['run_id']}: {status}",
                    file=sys.stderr,
                )
                return 1
    return 0


def _approval_gate_failed(approval: dict | None) -> bool:
    if not approval:
        return False
    required = bool(approval.get("required", approval.get("requires_human_approval")))
    status = str(approval.get("status") or "pending")
    return required and status in {"pending", "rejected"}


def _round_md(snapshot: dict) -> str:
    rnd = snapshot.get("round")
    verify = snapshot.get("verify") or {}
    dec = snapshot.get("decision") or {}
    lines = [f"# Round {rnd}", ""]
    lines.append(f"- Decisão: **{dec.get('outcome', '?')}** (`{dec.get('reason_code', '?')}`)")
    if dec.get("scope", {}).get("reason"):
        lines.append(f"- Escopo: {dec['scope']['reason']}")
    patch_sum = snapshot.get("patch_summary") or {}
    patch_art = snapshot.get("patch_artifact")
    files = patch_sum.get("files") or []
    files_str = ", ".join(f"`{f}`" for f in files) or "nenhum arquivo"
    lines.append(
        f"- Patch: `{patch_art or '(ausente)'}` "
        f"(+{patch_sum.get('added', 0)} -{patch_sum.get('removed', 0)}; {files_str})"
    )
    lines.append("")
    lines.append("## Checks")
    checks = verify.get("checks", []) if isinstance(verify, dict) else []
    for c in checks:
        status = "PASS" if c.get("passed") else "FAIL"
        lines.append(f"- `{c.get('name', c.get('command'))}`: {status} ({c.get('exit_code')})")
    if not checks:
        lines.append("- nenhum")
    lines.append("")
    lines.append("## Reviews")
    reviews = snapshot.get("reviews") or {}
    for reviewer, review in sorted(reviews.items()):
        findings = review.get("findings", []) if isinstance(review, dict) else []
        lines.append(
            f"- `{reviewer}`: {review.get('verdict', '?')}/{review.get('severity', 'low')} "
            f"({len(findings)} finding(s))"
        )
        for f in findings[:5]:
            if isinstance(f, dict):
                lines.append(
                    f"  - [{f.get('severity', 'low')}/{f.get('reason_code', 'UNSPECIFIED')}] "
                    f"{f.get('message', '')} — evidência: {f.get('evidence', '')}"
                )
    if not reviews:
        lines.append("- nenhuma")
    se = snapshot.get("self_eval") or {}
    if se:
        lines.append("")
        lines.append("## Self-eval")
        lines.append(f"- Score: {se.get('score')} rec={se.get('recommendation')}")
        flaky = (se.get("stability") or {}).get("flaky_checks", [])
        if flaky:
            lines.append(f"- Flaky checks: {[f.get('name') for f in flaky]}")
        if se.get("risk_signals"):
            lines.append(f"- Risk signals: {se.get('risk_signals')}")
    lines.append("")
    patch = snapshot.get("patch")
    if patch:
        lines.append("## Patch")
        lines.append("```diff")
        lines.append(patch.rstrip())
        lines.append("```")
        lines.append("")
    return "\n".join(lines)


def _cmd_report(args: argparse.Namespace) -> int:
    path = Path(args.run_dir) / args.run_id
    decision = read_json(path / DECISION_JSON)
    verify = read_json(path / VERIFY_JSON)
    if decision is None and not (path / SUMMARY_MD).exists():
        print(f"gauntlet: run '{args.run_id}' nao encontrado em {args.run_dir}", file=sys.stderr)
        return 2

    rounds = read_rounds(path)
    approval_obj = read_json(path / APPROVAL_JSON)
    if args.round is not None:
        rounds = [r for r in rounds if r.get("round") == args.round]
        if not rounds:
            print(
                f"gauntlet: round {args.round} nao encontrado em {args.run_id}",
                file=sys.stderr,
            )
            return 2

    if args.format == "json":
        approval = read_json(path / APPROVAL_JSON)
        payload = {
            "run_id": args.run_id,
            "mode": (decision or {}).get("mode"),
            "mode_requested": (decision or {}).get("mode_requested"),
            "mode_selected": (decision or {}).get("mode_selected"),
            "mode_reason": (decision or {}).get("mode_reason"),
            "plan": read_json(path / PLAN_JSON),
            "lanes": read_json(path / LANES_JSON),
            "best_of_n": (decision or {}).get("best_of_n") or read_json(path / "best_of_n.json"),
            "self_eval": read_json(path / SELF_EVAL_JSON),
            "approval": approval,
            "cost": read_json(path / COST_JSON),
            "decision": decision,
            "verify": verify,
            "rounds": rounds,
        }
        if args.round is not None:
            payload["round"] = args.round
        content = json.dumps(payload, indent=2, ensure_ascii=False)
    elif args.format == "github":
        se = read_json(path / SELF_EVAL_JSON) or {}
        approval = read_json(path / APPROVAL_JSON) or {}
        risks = ", ".join(se.get("risk_signals", [])) or "none"
        rec = se.get("recommendation", "?")
        outcome = (decision or {}).get("outcome") or "?"
        reason = (decision or {}).get("reason_code") or "?"
        mode = (decision or {}).get("mode")
        selected = (decision or {}).get("mode_selected")
        mode_reason = (decision or {}).get("mode_reason")
        sensitive = bool((se.get("policies") or {}).get("sensitive_action_required"))
        approval_status = approval.get("status", "none")
        approval_line = (
            f"  - `{path / 'approval.json'}`"
            if (path / "approval.json").exists()
            else "  - `approval.json`: (none)"
        )
        content = "\n".join(
            [
                f"## Gauntlet: {outcome} ({reason})",
                f"- Run: `{args.run_id}`",
                f"- Mode: {mode} (selected={selected}, reason={mode_reason})",
                f"- Self-eval: score={se.get('score')} rec={rec} risks=[{risks}]",
                f"- Sensitive action required: {sensitive}",
                (
                    f"- Approval: status={approval_status} "
                    f"actor={approval.get('actor')} note={approval.get('note')}"
                ),
                "- Artifacts:",
                f"  - `{path / 'decision.json'}`",
                f"  - `{path / 'self_eval.json'}`",
                f"  - `{path / 'summary.md'}`",
                approval_line,
                "",
            ]
        )
    else:
        if args.round is not None:
            content = _round_md(rounds[0])
        else:
            summary = path / SUMMARY_MD
            content = (
                summary.read_text(encoding="utf-8")
                if summary.exists()
                else "# Summary\n\n(ausente)\n"
            )
    if args.out:
        Path(args.out).write_text(content, encoding="utf-8")
        print(f"gauntlet report escrito em {args.out}")
    else:
        print(content, end="" if content.endswith("\n") else "\n")
    if getattr(args, "fail_on_pending_approval", False) and _approval_gate_failed(approval_obj):
        status = (approval_obj or {}).get("status", "pending")
        print(f"gauntlet: approval gate failed for {args.run_id}: {status}", file=sys.stderr)
        return 1
    return 0


def _cmd_memory(args: argparse.Namespace) -> int:
    path = memory_mod.memory_path(args.run_dir, args.memory_file)
    entries = memory_mod.read_memory(path)
    agg = memory_mod.aggregate(entries)
    agg["memory_file"] = str(path)
    if args.json:
        print(json.dumps(agg, indent=2, ensure_ascii=False))
    else:
        print(f"gauntlet memory: {path}")
        print(f"runs={agg['total_runs']} pass_rate={agg['pass_rate']}")
        print(f"outcomes={agg['outcomes']}")
        print(f"reasons={agg['reasons']}")
        print(f"modes={agg['modes']}")
    return 0


def _cmd_replay(args: argparse.Namespace) -> int:
    path = Path(args.run_dir) / args.run_id
    decision = read_json(path / DECISION_JSON)
    if decision is None and not (path / SUMMARY_MD).exists():
        print(f"gauntlet: run '{args.run_id}' nao encontrado em {args.run_dir}", file=sys.stderr)
        return 2
    rounds = read_rounds(path)
    approval = read_json(path / APPROVAL_JSON)
    timeline = []
    for r in rounds:
        verify = r.get("verify") or {}
        dec = r.get("decision") or {}
        se = r.get("self_eval") or {}
        reviews = r.get("reviews") or {}
        checks = verify.get("checks", []) if isinstance(verify, dict) else []
        timeline.append(
            {
                "round": r.get("round"),
                "decision": {"outcome": dec.get("outcome"), "reason_code": dec.get("reason_code")},
                "timing": dec.get("timing") or verify.get("timing"),
                "checks": {
                    "total": len(checks),
                    "passed": sum(1 for c in checks if c.get("passed")),
                    "failed": [c.get("name") for c in checks if not c.get("passed")],
                    "durations_ms": {c.get("name"): c.get("duration_ms") for c in checks},
                },
                "reviews": {
                    name: {"verdict": rv.get("verdict"), "severity": rv.get("severity")}
                    for name, rv in sorted(reviews.items())
                    if isinstance(rv, dict)
                },
                "self_eval": {
                    "score": se.get("score"),
                    "recommendation": se.get("recommendation"),
                    "risk_signals": se.get("risk_signals", []),
                    "flaky_checks": (se.get("stability") or {}).get("flaky_checks", []),
                },
                "patch_summary": r.get("patch_summary"),
                "artifacts": {
                    "patch": r.get("patch_artifact"),
                    "round_dir": f"rounds/round-{r.get('round')}/",
                },
            }
        )
    payload = {
        "run_id": args.run_id,
        "outcome": (decision or {}).get("outcome"),
        "reason_code": (decision or {}).get("reason_code"),
        "approval": approval,
        "cost": read_json(path / COST_JSON),
        "rounds": timeline,
    }
    if args.json:
        print(json.dumps(payload, indent=2, ensure_ascii=False))
    else:
        outcome = (decision or {}).get("outcome")
        reason = (decision or {}).get("reason_code")
        print(f"gauntlet replay: {args.run_id} -> {outcome} ({reason})")
        if approval:
            print(
                "- approval: "
                f"required={approval.get('required', approval.get('requires_human_approval'))} "
                f"status={approval.get('status', 'pending')} actor={approval.get('actor')}"
            )
        for t in timeline:
            se = t["self_eval"]
            checks = t["checks"]
            failed = ", ".join(checks["failed"]) or "-"
            dur = (t.get("timing") or {}).get("duration_seconds")
            dur_s = f" {dur}s" if dur is not None else ""
            print(
                f"- round {t['round']}: {t['decision']['outcome']} "
                f"({t['decision']['reason_code']}){dur_s} "
                f"checks={checks['passed']}/{checks['total']} failed=[{failed}] "
                f"score={se.get('score')} rec={se.get('recommendation')}"
            )
            flaky = se.get("flaky_checks") or []
            if flaky:
                names = ", ".join(f.get("name", "?") for f in flaky)
                print(f"  flaky_checks=[{names}]")
            if se.get("risk_signals"):
                print(f"  risks={se['risk_signals']}")
    if getattr(args, "fail_on_pending_approval", False) and _approval_gate_failed(approval):
        status = (approval or {}).get("status", "pending")
        print(f"gauntlet: approval gate failed for {args.run_id}: {status}", file=sys.stderr)
        return 1
    return 0


def _cmd_approval_decision(args: argparse.Namespace) -> int:
    from datetime import UTC, datetime

    path = Path(args.run_dir) / args.run_id
    if not path.exists():
        print(f"gauntlet: run '{args.run_id}' nao encontrado em {args.run_dir}", file=sys.stderr)
        return 2
    approval = read_json(path / APPROVAL_JSON)
    if approval is None:
        print(
            f"gauntlet: approval.json nao encontrado para run '{args.run_id}' "
            "(nenhuma aprovação requerida)",
            file=sys.stderr,
        )
        return 2
    status = "approved" if args.command == "approve" else "rejected"
    updated = {
        **approval,
        "required": bool(approval.get("required", approval.get("requires_human_approval", True))),
        "requires_human_approval": bool(
            approval.get("required", approval.get("requires_human_approval", True))
        ),
        "status": status,
        "actor": args.actor,
        "note": args.note,
        "updated_at": datetime.now(UTC).isoformat(),
        "auto_merge": False,
    }
    RunStore(args.run_dir, args.run_id).write_approval(updated)
    if args.json:
        print(json.dumps(updated, indent=2, ensure_ascii=False))
    else:
        print(f"gauntlet {args.command}: {args.run_id} -> {status}")
    return 0


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        if args.command == "run":
            return _cmd_run(args)
        if args.command == "status":
            return _cmd_status(args)
        if args.command == "report":
            return _cmd_report(args)
        if args.command == "memory":
            return _cmd_memory(args)
        if args.command == "replay":
            return _cmd_replay(args)
        if args.command in {"approve", "reject"}:
            return _cmd_approval_decision(args)
    except ConfigError as exc:
        print(f"gauntlet: configuracao invalida: {exc}", file=sys.stderr)
        return 2
    except Exception as exc:  # erro interno inesperado -> exit 3 (fail-closed)
        print(f"gauntlet: erro interno: {exc}", file=sys.stderr)
        return 3
    return 2
