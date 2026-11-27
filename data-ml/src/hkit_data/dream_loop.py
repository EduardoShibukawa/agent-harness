"""Dream Loop internals: LLM client, metrics, telemetry and observability.

Pure decision logic (JSONL parsing, scoring, filtering) is kept separate from
the imperative shells that write files or spawn subprocesses. All subprocesses
that reach an LLM export ``HKIT_NO_WRAP=1`` so plugins never trigger spurious
``hkit run wrap`` sessions.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any

DEFAULT_MODEL = "cent-ai/hy4-flash-free"


def resolve_repo(repo: str | Path | None) -> Path:
    """Resolve the target repo strictly from --repo / HKIT_REPO / cwd."""
    raw = repo if repo is not None else os.environ.get("HKIT_REPO", ".")
    return Path(raw).resolve()


def env_flag(name: str) -> bool:
    """True only for the canonical ``1`` value."""
    return os.environ.get(name) == "1"


def llm_env() -> dict[str, str]:
    """Environment for every LLM-bound subprocess (no wrapping, no session id)."""
    env = os.environ.copy()
    env["HKIT_NO_WRAP"] = "1"
    env["ORCA_AGENT_SESSION_ID"] = ""
    return env


def parse_simple_yaml(text: str) -> dict[str, Any]:
    """Parse the small nested ``key: value`` subset used by bot.yaml."""
    root: dict[str, Any] = {}
    stack: list[tuple[int, dict[str, Any]]] = [(-1, root)]
    for line in text.splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        indent = len(line) - len(line.lstrip(" "))
        key, sep, raw = line.strip().partition(":")
        if not sep:
            continue
        while stack and indent <= stack[-1][0]:
            stack.pop()
        parent = stack[-1][1] if stack else root
        value = raw.strip().strip("\"'")
        if not value:
            child: dict[str, Any] = {}
            parent[key.strip()] = child
            stack.append((indent, child))
        else:
            parent[key.strip()] = value
    return root


def load_bot_config(path: Path) -> dict[str, Any]:
    """Read bot.yaml into plain dicts; raise ValueError on malformed content."""
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as exc:
        raise ValueError(f"falha ao ler bot.yaml: {exc}") from exc
    config = parse_simple_yaml(text)
    for role in ("dreamer", "lucid", "architect"):
        if not isinstance(config.get(role), dict):
            raise ValueError(f"bot.yaml inválido: falta papel {role}")
    if not isinstance(config.get("loop"), dict):
        raise ValueError("bot.yaml inválido: falta bloco loop")
    return config


def load_bot_loop(config: dict[str, Any]) -> dict[str, Any]:
    """Coerce the loop block knobs to their runtime types."""
    loop = config["loop"]
    return {
        "level": int(loop.get("level", 1)),
        "max_iters": max(1, int(loop.get("max_iters", 1))),
        "token_budget": int(loop.get("token_budget", 500_000)),
        "eval_threshold": float(loop.get("eval_threshold", 0.85)),
    }


def resolve_prompt_path(bot_dir: Path, role: dict[str, Any]) -> Path:
    """Absolute prompt paths are used verbatim; relative ones join the bot dir."""
    candidate = Path(str(role.get("prompt", "")))
    return candidate if candidate.is_absolute() else bot_dir / candidate


def prompt_text(bot_dir: Path, role: dict[str, Any]) -> str:
    """Read the role's prompt file, falling back to the configured name."""
    fallback = str(role.get("prompt", ""))
    try:
        return resolve_prompt_path(bot_dir, role).read_text(encoding="utf-8")
    except OSError:
        return fallback


def route_pool_model(repo: Path, pool: str) -> str | None:
    """Ask the Rust core for a pool model; ``None`` when it cannot be resolved."""
    if env_flag("HKIT_DREAM_OFFLINE"):
        return None
    try:
        result = subprocess.run(
            ["hkit", "route", "--pool", pool, "--format", "json", "--repo", str(repo)],
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if result.returncode != 0:
        return None
    try:
        payload = json.loads(result.stdout)
    except (ValueError, TypeError):
        return None
    model = payload.get("primary") if isinstance(payload, dict) else None
    return str(model) if isinstance(model, str) and model.strip() else None


def resolve_model(repo: Path, pool: str) -> str:
    """Resolve a model via env override, then ``hkit route``, then the default."""
    override = os.environ.get("HKIT_DREAM_MODEL", "").strip()
    if override:
        return override
    return route_pool_model(repo, pool) or DEFAULT_MODEL


def _find_number(value: Any, key: str) -> float | None:
    if isinstance(value, dict):
        if isinstance(value.get(key), (int, float)) and not isinstance(value[key], bool):
            return float(value[key])
        for nested in value.values():
            found = _find_number(nested, key)
            if found is not None:
                return found
    elif isinstance(value, list):
        for nested in value:
            found = _find_number(nested, key)
            if found is not None:
                return found
    return None


def _json_text(value: Any) -> str:
    if isinstance(value, str):
        return value
    if isinstance(value, dict):
        for key in ("text", "content", "output", "result"):
            if isinstance(value.get(key), str):
                return value[key]
        return "\n".join(_json_text(v) for v in value.values())
    if isinstance(value, list):
        return "\n".join(_json_text(v) for v in value)
    return ""


def _extract_event_text(value: Any) -> str:
    if not isinstance(value, dict):
        return _json_text(value)
    kind = value.get("type")
    if kind in ("step_start", "step_finish", "reasoning", "tool_use"):
        return ""
    if kind == "text":
        part = value.get("part")
        if isinstance(part, dict) and isinstance(part.get("text"), str):
            return part["text"]
        return value.get("text", "") if isinstance(value.get("text"), str) else ""
    parts = value.get("parts")
    if isinstance(parts, list):
        texts = [
            p["text"]
            for p in parts
            if isinstance(p, dict)
            and p.get("type") != "reasoning"
            and isinstance(p.get("text"), str)
        ]
        if texts:
            return "\n".join(texts)
    return _json_text(value)


def _extract_tokens(value: Any) -> int:
    found = _find_number(value, "tokens")
    if found is not None:
        return max(0, int(found))
    obj = value.get("tokens")
    if obj is None and isinstance(value.get("part"), dict):
        obj = value["part"].get("tokens")
    if not isinstance(obj, dict):
        return 0
    if isinstance(obj.get("total"), int):
        return max(0, obj["total"])
    return max(0, int(obj.get("input", 0))) + max(0, int(obj.get("output", 0)))


def parse_opencode_jsonl(raw: str) -> dict[str, Any]:
    """Parse opencode's JSON/JSONL stream into ``{text, tokens, cost_usd}``."""
    trimmed = raw.strip()
    if not trimmed:
        raise ValueError("resposta opencode vazia")
    texts: list[str] = []
    tokens = 0
    cost = 0.0
    parsed = 0
    for line in trimmed.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            event = json.loads(line)
        except ValueError:
            continue
        parsed += 1
        text = _extract_event_text(event)
        if text:
            texts.append(text)
        tokens += _extract_tokens(event)
        number = _find_number(event, "cost")
        if number is not None:
            cost += number
    if parsed == 0:
        raise ValueError(f"resposta opencode não é JSON/JSONL válido; stdout={trimmed}")
    return {"text": "\n".join(texts), "tokens": tokens, "cost_usd": cost}


def call_llm(
    repo: Path, model: str, role_name: str, pool: str, body: str, context: str
) -> dict[str, Any]:
    """Run opencode for one role and parse its JSONL output."""
    binary = os.environ.get("HKIT_OPENCODE_BIN", "opencode")
    prompt = f"You are the {role_name} agent (pool {pool}).\n\n{body}"
    if context.strip():
        prompt += f"\n\n## Context\n\n{context}"
    try:
        result = subprocess.run(
            [
                binary,
                "--standalone",
                "run",
                "--model",
                model,
                "--format",
                "json",
                "--archived",
                "--auto",
                prompt,
            ],
            cwd=repo,
            env=llm_env(),
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as exc:
        raise RuntimeError(f"falha ao executar {binary}: {exc}") from exc
    if result.returncode != 0:
        raise RuntimeError(f"{binary} run falhou: {result.stderr}")
    return parse_opencode_jsonl(result.stdout)


def offline_output(role: dict[str, Any], body: str, context: str) -> dict[str, Any]:
    """Deterministic LLM stand-in used by ``HKIT_DREAM_OFFLINE=1``."""
    summary = context.splitlines()[0] if context.splitlines() else ""
    text = (
        f"# {role['role']} (offline backend)\n"
        f"# role={role['role']} pool={role['pool']}\n"
        f"# summary: {summary}\n\n{body}\n"
    )
    return {"text": text, "tokens": len(text), "cost_usd": 0.0}


def run_role(
    repo: Path,
    role: dict[str, Any],
    bot_dir: Path,
    body: str,
    context: str,
) -> dict[str, Any]:
    """Dispatch a role to the offline backend or to a real LLM."""
    if env_flag("HKIT_DREAM_OFFLINE"):
        return offline_output(role, body, context)
    model = resolve_model(repo, str(role.get("pool", "")))
    return call_llm(repo, model, str(role["role"]), str(role["pool"]), body, context)


def expected_markers(content: str) -> list[str]:
    """Extract non-empty ``expected:`` markers from answer-key text."""
    markers = []
    for line in content.splitlines():
        stripped = line.strip()
        if stripped.startswith("expected:"):
            marker = stripped.removeprefix("expected:").strip()
            if marker:
                markers.append(marker)
    return markers


def score_output(output: str, markers: list[str], threshold: float) -> dict[str, Any]:
    """Score a dreamer output against answer-key markers."""
    cases = [
        {
            "case_id": f"case-{i}",
            "expected": marker,
            "matched": marker in output,
        }
        for i, marker in enumerate(markers)
    ]
    matched = sum(1 for case in cases if case["matched"])
    score = matched / len(markers) if markers else 0.0
    return {
        "score": score,
        "pass": score >= threshold,
        "cases": cases,
        "rationale": f"matched {matched}/{len(markers)} expected markers",
    }


def parse_lucid_verdict(
    lucid_text: str, dreamer_text: str, markers: list[str], threshold: float
) -> dict[str, Any]:
    """Take a Lucid JSON verdict when valid, else fall back to local scoring."""
    verdict = score_output(dreamer_text, markers, threshold)
    trimmed = lucid_text.strip()
    if not trimmed:
        return verdict
    candidate = trimmed
    if not candidate.startswith("{"):
        start, end = candidate.find("{"), candidate.rfind("}")
        candidate = candidate[start : end + 1] if start < end else ""
    try:
        parsed = json.loads(candidate)
    except ValueError:
        parsed = None
    if (
        isinstance(parsed, dict)
        and isinstance(parsed.get("score"), (int, float))
        and isinstance(parsed.get("pass"), bool)
        and isinstance(parsed.get("cases"), list)
        and isinstance(parsed.get("rationale"), str)
    ):
        parsed["score"] = float(parsed["score"])
        parsed["pass"] = parsed["score"] >= threshold
        return parsed
    verdict["rationale"] += f" | lucid: {trimmed}"
    return verdict


def _metrics_append(repo: Path, line: str) -> None:
    metrics = repo / ".storage/metrics"
    metrics.mkdir(parents=True, exist_ok=True)
    path = metrics / "dream_loop.prom"
    with path.open("a", encoding="utf-8") as handle:
        handle.write(line + "\n")


def emit_iteration(
    bot: str, result: str, duration_secs: float, tokens: int, cost: float, repo: Path
) -> None:
    """Append Prometheus lines for one iteration."""
    for line in (
        f'dream_loop_iteration_total{{bot="{bot}",result="{result}"}} 1',
        f'dream_loop_iteration_duration_seconds{{bot="{bot}"}} {duration_secs}',
        f'dream_loop_token_usage{{bot="{bot}",role="all"}} {tokens}',
        f'dream_loop_cost_usd{{bot="{bot}",role="all"}} {cost}',
    ):
        _metrics_append(repo, line)


def emit_verdict(bot: str, case_id: str, score: float, passed: bool, repo: Path) -> None:
    """Append verdict score/pass metrics."""
    _metrics_append(repo, f'dream_verdict_score{{bot="{bot}",case_id="{case_id}"}} {score}')
    flag = 1 if passed else 0
    _metrics_append(repo, f'dream_verdict_pass{{bot="{bot}",case_id="{case_id}"}} {flag}')


def emit_architect(bot: str, change_type: str, accepted: bool, repo: Path) -> None:
    """Append architect proposal/acceptance metrics."""
    _metrics_append(
        repo,
        f'dream_architect_changes_proposed{{bot="{bot}",change_type="{change_type}"}} 1',
    )
    suffix = "accepted" if accepted else "rejected"
    _metrics_append(repo, f'dream_architect_changes_{suffix}{{bot="{bot}"}} 1')


def telemetry_path(repo: Path, bot: str) -> Path:
    return repo / ".storage/dream_loop" / bot / "iterations.jsonl"


def verdict_path(repo: Path, bot: str) -> Path:
    return repo / ".hkit/bots" / bot / "verdict.json"


def load_records(repo: Path, bot: str) -> list[dict[str, Any]]:
    """Read iteration telemetry, discarding malformed lines."""
    path = telemetry_path(repo, bot)
    if not path.exists():
        return []
    records = []
    for line in path.read_text(encoding="utf-8").splitlines():
        try:
            record = json.loads(line)
        except ValueError:
            continue
        if isinstance(record, dict):
            records.append(record)
    return records


def load_verdict(repo: Path, bot: str) -> Any | None:
    """Read the aggregate verdict file when present and valid."""
    path = verdict_path(repo, bot)
    if not path.exists():
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except ValueError:
        return None


def since_cutoff(since: str) -> str | None:
    """Turn a duration (``7d``/``12h``) into an ISO timestamp; ``all`` -> None."""
    trimmed = since.strip()
    if not trimmed or trimmed == "all":
        return None
    now = datetime.now(UTC)
    match = re.fullmatch(r"(\d+)([dh])", trimmed)
    if match:
        amount = int(match.group(1))
        delta = timedelta(days=amount) if match.group(2) == "d" else timedelta(hours=amount)
        return (now - delta).isoformat()
    return trimmed


def filter_since(records: list[dict[str, Any]], since: str) -> list[dict[str, Any]]:
    cutoff = since_cutoff(since)
    if cutoff is None:
        return list(records)
    return [r for r in records if str(r.get("timestamp_utc", "")) >= cutoff]


def run_status(bot: str, repo: Path, compact: bool = False) -> int:
    records = load_records(repo, bot)
    print(f"dream-loop status: bot={bot} iterations={len(records)}")
    if records:
        last = records[-1]
        state = "pass" if last.get("pass") else "fail"
        print(
            f"  status={state} score={float(last.get('score', 0.0)):.3} "
            f"model={last.get('model', '')} version={last.get('version', 0)}"
        )
    else:
        print("  status=pending (sem iterações)")
    metrics = repo / ".storage/metrics/dream_loop.prom"
    if not compact and metrics.exists():
        for line in metrics.read_text(encoding="utf-8").splitlines():
            if bot in line:
                print(f"  {line}")
    return 0


def run_quality(bot: str, repo: Path, since: str) -> int:
    used = filter_since(load_records(repo, bot), since)
    total = len(used)
    passed = sum(1 for r in used if r.get("pass"))
    pass_rate = passed / total if total else 0.0
    avg = sum(float(r.get("score", 0.0)) for r in used) / total if total else 0.0
    print(f"dream-loop quality: bot={bot} since={since}")
    print(f"  pass_rate={pass_rate:.3} avg_score={avg:.3} samples={total}")
    return 0


def run_architect_report(bot: str, repo: Path) -> int:
    proposed = [r for r in load_records(repo, bot) if r.get("change_type", "none") != "none"]
    deltas = [f"{r.get('version', 0)}:{float(r.get('score', 0.0)):.3}" for r in proposed]
    changes = sorted({str(r.get("change_type", "")) for r in proposed})
    print(f"dream-loop architect-report: bot={bot}")
    print(f"  change_types=[{','.join(changes)}] score_deltas=[{','.join(deltas)}]")
    return 0


def run_cost(bot: str, repo: Path, since: str) -> int:
    used = filter_since(load_records(repo, bot), since)
    total = max(0.0, sum(float(r.get("cost_usd", 0.0)) for r in used))
    tokens = sum(int(r.get("tokens", 0)) for r in used)
    print(f"dream-loop cost: bot={bot} since={since}")
    print(f"  total_cost={total:.4f} tokens={tokens}")
    return 0


def run_trace(bot: str, repo: Path, iteration: int) -> int:
    print(f"dream-loop trace: bot={bot} iteration={iteration}")
    record = next(
        (r for r in load_records(repo, bot) if r.get("iteration") == iteration),
        None,
    )
    if record is None:
        print("  (sem dados para esta iteração)")
        return 0
    print("  " + json.dumps(record, sort_keys=True))
    verdict = load_verdict(repo, bot)
    if verdict is not None:
        print(f"  verdict={json.dumps(verdict, sort_keys=True)}")
    return 0
