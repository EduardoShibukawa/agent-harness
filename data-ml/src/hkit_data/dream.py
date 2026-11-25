"""Unified ``hkit-dream`` CLI: dream-loop, orchestrate, bootstrap, mine and eval.

The repository is resolved exclusively from ``--repo`` / ``HKIT_REPO`` / cwd;
there is no path derived from this file's location. Pool models come from the
Rust core via ``hkit route --pool <pool> --format json`` (see ``dream_loop``),
so no second harness.yaml parser is kept here.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import time
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from hkit_data.dream_loop import (
    emit_architect,
    emit_iteration,
    emit_verdict,
    env_flag,
    expected_markers,
    load_bot_config,
    load_bot_loop,
    parse_lucid_verdict,
    prompt_text,
    resolve_model,
    resolve_prompt_path,
    resolve_repo,
    run_architect_report,
    run_cost,
    run_quality,
    run_role,
    run_status,
    run_trace,
    telemetry_path,
)

CONTRACT_VERSION = "1"
FALLBACK_GOLD = Path(".storage/medallion/gold/session_signals.parquet")
PROJECT_GOLD_GLOB = ".storage/medallion/projects/*/gold/session_signals.parquet"


def project_name(repo: Path) -> str:
    """Read ``project_name:`` from harness.yaml with a minimal line scan."""
    harness = repo / "harness.yaml"
    if not harness.exists():
        return ""
    for line in harness.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if not stripped.startswith("project_name:"):
            continue
        return stripped.split(":", 1)[1].split("#", 1)[0].strip().strip("\"'")
    return ""


def resolve_gold_path(repo: Path) -> Path | None:
    """Resolve session_signals.parquet: project path, scan, legacy fallback."""
    project = project_name(repo)
    if project:
        safe = re.sub(r"[^A-Za-z0-9._-]", "-", project)
        candidate = repo / ".storage/medallion/projects" / safe / "gold" / "session_signals.parquet"
        if candidate.exists():
            return candidate
    matches = sorted(repo.glob(PROJECT_GOLD_GLOB))
    if matches:
        return matches[0]
    fallback = repo / FALLBACK_GOLD
    return fallback if fallback.exists() else None


def mine_eval_cases(bot_slug: str, repo_path: str) -> list[dict[str, Any]]:
    """Mine eval cases from Gold telemetry for sessions with pain_score >= 0.3."""
    repo = Path(repo_path)
    gold = resolve_gold_path(repo)
    if gold is None:
        raise FileNotFoundError(f"gold session_signals.parquet missing under: {repo}")
    import duckdb

    con = duckdb.connect()
    try:
        rows = con.execute(
            f"SELECT record_id, title, content_redacted, pain_score, agent, model "
            f'FROM "{gold}" WHERE pain_score >= 0.3 ORDER BY pain_score DESC LIMIT 50'
        ).fetchall()
    finally:
        con.close()
    cases: list[dict[str, Any]] = []
    for record_id, title, content, pain_score, agent, model in rows:
        cases.append(
            {
                "case_id": f"{bot_slug}:{record_id}",
                "input": title or "",
                "expected_output": content or "",
                "pain_score": float(pain_score) if pain_score is not None else 0.0,
                "source": "session_signals.parquet",
                "agent": agent or "",
                "model": model or "",
            }
        )
    return cases


def append_expected_cases(bot_slug: str, repo_path: str, cases: list[dict[str, Any]]) -> int:
    """Append deduped ``expected:`` markers for mined cases to answer-key.md."""
    repo = Path(repo_path)
    ak_path = repo / ".hkit/bots" / bot_slug / "answer-key.md"
    ak_path.parent.mkdir(parents=True, exist_ok=True)
    existing = ak_path.read_text(encoding="utf-8") if ak_path.exists() else ""
    seen = set(expected_markers(existing))
    additions: list[str] = []
    for case in cases:
        marker = str(case.get("case_id") or "").strip()
        if not marker or marker in seen:
            continue
        seen.add(marker)
        additions.append(f"expected: {marker}")
    if additions:
        separator = "" if not existing or existing.endswith("\n") else "\n"
        with ak_path.open("a", encoding="utf-8") as handle:
            handle.write(separator + "\n".join(additions) + "\n")
    return len(additions)


def verify_eval(bot_slug: str, repo_path: str, answer_key: str) -> dict[str, Any]:
    """Score the dreamer output against the answer-key and persist a verdict."""
    repo = Path(repo_path)
    ak_path = Path(answer_key)
    if not ak_path.is_absolute():
        ak_path = repo / ak_path
    if not ak_path.exists():
        raise FileNotFoundError(f"answer-key missing: {ak_path}")
    expected = expected_markers(ak_path.read_text(encoding="utf-8"))
    bot_dir = repo / ".hkit/bots" / bot_slug
    output_path = bot_dir / "outputs" / "output.md"
    output = output_path.read_text(encoding="utf-8") if output_path.exists() else ""
    cases = [
        {
            "case_id": f"{bot_slug}:case-{i}",
            "expected": marker,
            "matched": marker in output,
        }
        for i, marker in enumerate(expected)
    ]
    matched = sum(1 for case in cases if case["matched"])
    verdict = {
        "bot": bot_slug,
        "cases": cases,
        "pass_rate": matched / len(expected) if expected else 0.0,
        "expected_count": len(expected),
        "matched_count": matched,
    }
    out = bot_dir / "verdict.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(verdict, indent=2), encoding="utf-8")
    return verdict


def _emit(text: str) -> None:
    print(text)


def run_bootstrap(name: str, level: int, fs_globs: str, repo: Path) -> int:
    """Create ``.hkit/bots/<name>/`` with a valid bot.yaml and prompt stubs."""
    if not (repo / "harness.yaml").exists():
        print(f"hkit bootstrap: harness.yaml não encontrado em {repo}", file=sys.stderr)
        return 1
    bot_dir = repo / ".hkit/bots" / name
    (bot_dir / "versions").mkdir(parents=True, exist_ok=True)
    bot_yaml = rf"""dreamer:
  role: implementer
  pool: dreamer
  prompt: "dreamer.md"
  tools: [read, write, bash, grep, glob, task]
  fs_globs:
    - "{fs_globs}"
    - ".hkit/bots/{name}/**"
    - "!/.hkit/bots/{name}/answer-key.md"
    - "!/.hkit/bots/{name}/lucid.md"
    - "!/.hkit/bots/{name}/architect.md"

lucid:
  role: reviewer
  pool: lucid
  prompt: "lucid.md"
  tools: [read]
  fs_globs:
    - ".hkit/bots/{name}/answer-key.md"
    - ".hkit/bots/{name}/outputs/**"
    - "!/.hkit/bots/{name}/dreamer.md"
    - "!/.hkit/bots/{name}/architect.md"

architect:
  role: curator
  pool: architect
  prompt: "architect.md"
  tools: [read, write]
  fs_globs:
    - ".hkit/bots/{name}/dreamer.md"
    - ".hkit/bots/{name}/verdict.json"
    - ".hkit/bots/{name}/versions/**"
  write_globs:
    - ".hkit/bots/{name}/versions/**"

loop:
  level: {level}
  max_iters: 10
  token_budget: 500000
  eval_threshold: 0.85

metrics:
  primary: ["answer_key_match", "pain_score"]
  secondary: ["user_correction_count", "tokens_used", "iteration_count"]
  thresholds:
    answer_key_match: 0.85
    pain_score: 0.3
    max_tokens_per_iter: 50000
"""
    try:
        (bot_dir / "bot.yaml").write_text(bot_yaml, encoding="utf-8")
        for prompt in ("dreamer.md", "lucid.md", "architect.md", "answer-key.md"):
            path = bot_dir / prompt
            if not path.exists():
                path.write_text(
                    f"# {prompt}\n# Substitua pelo conteúdo do prompt adequado.\n",
                    encoding="utf-8",
                )
    except OSError as exc:
        print(f"hkit bootstrap: falha ao escrever arquivos: {exc}", file=sys.stderr)
        return 1
    print(f"bootstrap dream-loop: criado .hkit/bots/{name}/bot.yaml (level {level})")
    print(f"bootstrap dream-loop: estrutura criada em .hkit/bots/{name}/")
    return 0


def run_mine(bot: str, repo: Path) -> int:
    """Mine Gold cases and append them to the bot's answer-key."""
    if not (repo / "harness.yaml").exists():
        print(f"hkit mine: harness.yaml não encontrado em {repo}", file=sys.stderr)
        return 1
    if not (repo / ".hkit/bots" / bot).exists():
        print(f"hkit mine: bot '{bot}' não encontrado", file=sys.stderr)
        return 1
    try:
        cases = mine_eval_cases(bot, str(repo))
        appended = append_expected_cases(bot, str(repo), cases)
    except FileNotFoundError as exc:
        print(str(exc), file=sys.stderr)
        return 1
    _emit(json.dumps({"cases_mined": len(cases), "cases_appended": appended, "cases": cases}))
    return 0


def run_eval(eval_path: Path, bot: str, repo: Path) -> int:
    """Evaluate the dreamer output against an answer-key file."""
    if not (repo / "harness.yaml").exists():
        print(f"hkit verify --eval: harness.yaml não encontrado em {repo}", file=sys.stderr)
        return 1
    try:
        verdict = verify_eval(bot, str(repo), str(eval_path))
    except FileNotFoundError as exc:
        print(str(exc), file=sys.stderr)
        return 1
    _emit(json.dumps(verdict))
    return 0


def _read_approval(level: int) -> bool:
    if env_flag("HKIT_AUTO_APPROVE") or env_flag("HIKIT_AUTO_APPROVE"):
        return True
    if level < 2:
        return True
    try:
        line = sys.stdin.readline()
    except OSError:
        return False
    return line.strip().lower() in {"y", "yes", "s", "sim"}


def _write_version(bot_dir: Path, version: int, text: str, verdict: dict[str, Any]) -> None:
    versions = bot_dir / "versions"
    versions.mkdir(parents=True, exist_ok=True)
    content = (
        f"# v{version}-dreamer.md\n"
        f"# score={float(verdict['score']):.3f} pass={verdict['pass']} threshold\n"
        f"# rationale: {verdict['rationale']}\n\n{text}\n"
    )
    (versions / f"v{version}-dreamer.md").write_text(content, encoding="utf-8")


def _record_iteration(record: dict[str, Any], repo: Path, bot_name: str) -> None:
    path = telemetry_path(repo, bot_name)
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as handle:
        handle.write(json.dumps(record, separators=(",", ":")) + "\n")
    result = "success" if record["pass"] else "fail"
    emit_iteration(
        bot_name, result, record["duration_secs"], record["tokens"], record["cost_usd"], repo
    )
    emit_verdict(bot_name, "aggregate", record["score"], record["pass"], repo)
    if record["change_type"] != "none":
        emit_architect(bot_name, record["change_type"], record["approved"], repo)


def run_orchestrate(bot_path: Path, repo: Path) -> int:
    """Run the self-improving dreamer -> lucid -> architect loop."""
    if bot_path.is_dir():
        bot_path = bot_path / "bot.yaml"
    try:
        config = load_bot_config(bot_path)
        loop_cfg = load_bot_loop(config)
    except ValueError as exc:
        print(f"hkit orchestrate: {exc}", file=sys.stderr)
        return 1
    bot_dir = bot_path.parent
    bot_name = bot_dir.name or "bot"
    max_iters = loop_cfg["max_iters"]
    threshold = loop_cfg["eval_threshold"]
    answer_key_path = bot_dir / "answer-key.md"
    answer_key_text = (
        answer_key_path.read_text(encoding="utf-8") if answer_key_path.exists() else ""
    )
    markers = expected_markers(answer_key_text)
    active_dreamer = prompt_text(bot_dir, config["dreamer"])
    telemetry = telemetry_path(repo, bot_name)
    if telemetry.exists():
        telemetry.unlink()
    print(
        f"hkit orchestrate: loop level={loop_cfg['level']} max_iters={max_iters} "
        f"budget={loop_cfg['token_budget']} threshold={threshold:.2f}"
    )

    last_pass = False
    total_tokens = 0
    for iteration in range(1, max_iters + 1):
        started = time.monotonic()
        version = iteration
        output_path = bot_dir / "outputs" / "output.md"
        verdict_file = bot_dir / "verdict.json"
        for stale in (output_path, verdict_file):
            if stale.exists():
                stale.unlink()
        model = resolve_model(repo, str(config["dreamer"].get("pool", "")))
        try:
            dreamer = run_role(
                repo,
                config["dreamer"],
                bot_dir,
                active_dreamer,
                f"iteration {iteration} version {version}",
            )
            output_path.parent.mkdir(parents=True, exist_ok=True)
            output_path.write_text(dreamer["text"], encoding="utf-8")
            total_tokens += dreamer["tokens"]
            lucid_ctx = (
                f"Evaluate dreamer output for iteration {iteration} "
                f"(threshold={threshold:.2f}).\n\n"
                f"### outputs/output.md\n{dreamer['text']}\n\n"
                f"### answer-key.md\n{answer_key_text}\n\n"
                'Return ONLY valid JSON: {"score": <0..1>, "pass": <bool>, '
                '"cases": [{"case_id": str, "expected": str, "matched": bool}], "rationale": str}.'
            )
            lucid = run_role(
                repo,
                config["lucid"],
                bot_dir,
                prompt_text(bot_dir, config["lucid"]),
                lucid_ctx,
            )
            total_tokens += lucid["tokens"]
        except (RuntimeError, ValueError, OSError) as exc:
            print(f"hkit orchestrate: papel falhou: {exc}", file=sys.stderr)
            return 1

        verdict = parse_lucid_verdict(lucid["text"], dreamer["text"], markers, threshold)
        verdict_file.parent.mkdir(parents=True, exist_ok=True)
        verdict_file.write_text(json.dumps(verdict, indent=2), encoding="utf-8")
        approved = _read_approval(loop_cfg["level"]) if verdict["pass"] else False
        iter_tokens = dreamer["tokens"] + lucid["tokens"]
        iter_cost = dreamer["cost_usd"] + lucid["cost_usd"]

        change_type = "none"
        if not verdict["pass"]:
            verdict_json = json.dumps(verdict, indent=2)
            arch_ctx = (
                f"Propose improved dreamer prompt v{version + 1} after failure.\n\n"
                f"### Current dreamer prompt (v{version})\n{active_dreamer}\n\n"
                f"### verdict.json\n{verdict_json}\n\n"
                f"### answer-key.md\n{answer_key_text}\n\n"
                "Return ONLY the improved dreamer system prompt text."
            )
            try:
                architect = run_role(
                    repo,
                    config["architect"],
                    bot_dir,
                    prompt_text(bot_dir, config["architect"]),
                    arch_ctx,
                )
            except (RuntimeError, ValueError, OSError) as exc:
                print(f"hkit orchestrate: architect falhou: {exc}", file=sys.stderr)
                return 1
            total_tokens += architect["tokens"]
            iter_tokens += architect["tokens"]
            iter_cost += architect["cost_usd"]
            revised = architect["text"].strip()
            if revised:
                active_dreamer = revised
            _write_version(bot_dir, version + 1, active_dreamer, verdict)
            change_type = "dreamer"

        record = {
            "iteration": iteration,
            "timestamp_utc": datetime.now(UTC).isoformat(),
            "version": version + 1,
            "score": verdict["score"],
            "pass": verdict["pass"],
            "tokens": iter_tokens,
            "cost_usd": iter_cost,
            "duration_secs": time.monotonic() - started,
            "model": model,
            "change_type": change_type,
            "approved": approved,
        }
        _record_iteration(record, repo, bot_name)
        print(
            f"  iteração {iteration}: score={float(verdict['score']):.2f} "
            f"pass={verdict['pass']} model={model} change={change_type}"
        )
        if total_tokens > loop_cfg["token_budget"] and not verdict["pass"]:
            print("  token budget excedido; encerrando")
            break
        if verdict["pass"]:
            last_pass = True
            if approved:
                if iteration > 1:
                    try:
                        resolve_prompt_path(bot_dir, config["dreamer"]).write_text(
                            active_dreamer, encoding="utf-8"
                        )
                    except OSError as exc:
                        print(f"hkit orchestrate: promover dreamer falhou: {exc}", file=sys.stderr)
                        return 1
                print(f"  aprovado: promovendo v{version + 1}")
            break

    print("hkit orchestrate: loop concluído")
    return 0 if last_pass else 1


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="hkit-dream")
    parser.add_argument("--contract-version", action="store_true")
    parser.add_argument("--compact", action="store_true")
    sub = parser.add_subparsers(dest="cmd")

    loop_parser = sub.add_parser("dream-loop")
    views = loop_parser.add_subparsers(dest="view", required=True)
    for view in ("status", "quality", "architect-report", "cost", "trace"):
        view_parser = views.add_parser(view)
        view_parser.add_argument("--bot", required=True)
        view_parser.add_argument("--repo")
        if view in ("quality", "cost"):
            view_parser.add_argument("--since", default="all")
        if view == "trace":
            view_parser.add_argument("--iteration", type=int, default=1)

    orchestrate = sub.add_parser("orchestrate")
    orchestrate.add_argument("--bot", required=True)
    orchestrate.add_argument("--repo")

    bootstrap = sub.add_parser("bootstrap")
    bootstrap.add_argument("--name", required=True)
    bootstrap.add_argument("--level", type=int, required=True)
    bootstrap.add_argument("--fs-globs", required=True)
    bootstrap.add_argument("--repo")

    mine = sub.add_parser("mine")
    mine.add_argument("--bot", required=True)
    mine.add_argument("--repo")

    eval_parser = sub.add_parser("eval")
    eval_parser.add_argument("--eval", dest="eval_path", required=True)
    eval_parser.add_argument("--bot", required=True)
    eval_parser.add_argument("--repo")
    return parser


def main(argv: list[str] | None = None) -> int:
    """Unified entrypoint for every ``hkit dream`` subcommand."""
    args = _build_parser().parse_args(argv)
    if args.contract_version:
        print(CONTRACT_VERSION)
        return 0
    if args.compact:
        os.environ["HKIT_COMPACT"] = "1"
    compact = args.compact or env_flag("HKIT_COMPACT")
    if not args.cmd:
        _build_parser().print_help()
        return 64

    repo = resolve_repo(getattr(args, "repo", None))
    if args.cmd == "dream-loop":
        bot = args.bot
        if args.view == "status":
            return run_status(bot, repo, compact)
        if args.view == "quality":
            return run_quality(bot, repo, args.since)
        if args.view == "architect-report":
            return run_architect_report(bot, repo)
        if args.view == "cost":
            return run_cost(bot, repo, args.since)
        return run_trace(bot, repo, args.iteration)
    if args.cmd == "orchestrate":
        return run_orchestrate(Path(args.bot).expanduser().resolve(), repo)
    if args.cmd == "bootstrap":
        return run_bootstrap(args.name, args.level, args.fs_globs, repo)
    if args.cmd == "mine":
        return run_mine(args.bot, repo)
    if args.cmd == "eval":
        return run_eval(Path(args.eval_path), args.bot, repo)
    return 64


if __name__ == "__main__":
    raise SystemExit(main())
