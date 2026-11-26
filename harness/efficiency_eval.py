#!/usr/bin/env python3
"""Camada 2B — Verificador/Eval contínuo de eficiência (ratchet monotônico).

Fonte única de métricas: `harness/eval.py` + este módulo. Nenhuma métrica é
duplicada em `crates/hkit-core/src/metrics.rs`.

Três funções públicas + CLI:
  * `load_efficiency_baseline(path)` — valida o baseline com Draft 2020-12 e
    checa coerção de policy.
  * `metrics_from_opencode_export(data, trace_metrics, hint_warnings_data)` —
    ingere `opencode session export` (fonte primária) com cross-check OTLP.
  * `evaluate_efficiency_gate(median, baseline, *, hint_delivery_gaps,
    flagged, gate_mode, enforce_no_harness)` — veredito trifásico.

O gate permanece 100% offline e determinístico: nenhuma chamada LLM ao vivo em
`hkit verify` / `hkit hook stop`. O modo `--live` (opcional) cria worktree
descartável destacada em `alti @ 4f9f1a6` e a remove ao finalizar; jamais
toca `protected_paths`. O baseline é read-only: `--print-rebase-patch` apenas
imprime uma sugestão (rebase é manual, pelo owner).

Saída: `0` = PASS, `1` = FAIL/INCONCLUSIVE, `2` = erro de config/schema/infra.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from dataclasses import fields
from pathlib import Path
from typing import Any, Iterator

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

from harness.eval import (  # E402: path setup must precede local imports
    EXPLORE_TOOLS,
    MUTATING_TOOLS,
    PASS_VERDICTS,
    RATIO_METRICS,
    RunMetrics,
    recompute_derived_metrics,
    telemetry_complete,
)

BASELINE_PATH = ROOT / "harness" / "golden" / "alti_efficiency_baseline.json"
SCHEMA_PATH = ROOT / "schemas" / "efficiency_baseline.schema.json"
FIXTURE_PATH = ROOT / "harness" / "tests" / "fixtures" / "opencode_export_min.json"

# Chaves numéricas agregáveis de RunMetrics (booleanos e strings tratados à parte).
_NUMERIC_KEYS: tuple[str, ...] = tuple(f.name for f in fields(RunMetrics) if f.type in ("int", "float"))


class EfficiencyConfigError(Exception):
    """Erro de configuração/schema/infra (exit 2)."""


def _read_json(path: Path) -> Any:
    try:
        with path.open(encoding="utf-8") as handle:
            return json.load(handle)
    except (OSError, ValueError) as exc:
        raise EfficiencyConfigError(f"cannot read {path}: {exc}") from exc


# ---------------------------------------------------------------------------
# A. Baseline: validação Draft 2020-12 + política
# ---------------------------------------------------------------------------


def load_efficiency_baseline(path: Path = BASELINE_PATH) -> dict[str, Any]:
    """Carrega e valida o baseline trifásico (schema + coerção de policy).

    Levanta `EfficiencyConfigError` em qualquer violação para que a CLI saia
    com código 2 (fail-closed). O arquivo nunca é mutado.
    """
    try:
        import jsonschema
    except ImportError as exc:  # pragma: no cover - dev group obrigatório
        raise EfficiencyConfigError("jsonschema>=4.22.0 is required") from exc

    baseline = _read_json(path)
    schema = _read_json(SCHEMA_PATH)
    try:
        jsonschema.Draft202012Validator(schema).validate(baseline)
    except jsonschema.ValidationError as exc:
        raise EfficiencyConfigError(f"baseline schema violation: {exc.message}") from exc

    policy = baseline["policy"]
    if policy["aggregation"] != "median":
        raise EfficiencyConfigError("policy.aggregation must be 'median'")
    if policy["min_runs"] < 1:
        raise EfficiencyConfigError("policy.min_runs must be >= 1")
    if not (0 <= policy["ratio_abs_tol"] < 1):
        raise EfficiencyConfigError("policy.ratio_abs_tol must be in [0, 1)")
    if not (0 < policy["cache_eviction_floor"] <= 1):
        raise EfficiencyConfigError("policy.cache_eviction_floor must be in (0, 1]")
    if policy["tolerance_pct"] < 0:
        raise EfficiencyConfigError("policy.tolerance_pct must be >= 0")
    if policy["gate_mode"] not in ("advisory_until_n3_arms", "enforced"):
        raise EfficiencyConfigError(f"unknown gate_mode: {policy['gate_mode']}")
    return baseline


# ---------------------------------------------------------------------------
# B. Agregação: mediana sobre TODOS os runs (outliers nunca descartados)
# ---------------------------------------------------------------------------


def _median_value(values: list[float]) -> float:
    return statistics.median(values)


def median_metrics(runs: list[RunMetrics]) -> RunMetrics:
    """Reduz N runs a um `RunMetrics` agregado por mediana.

    Derivados são recalculados por run antes da agregação (`recompute_derived_metrics`).
    `status` é `PASS` sse todos os runs são `PASS`; booleans usam `all()`.
    Campos string/identificadores herdam do primeiro run.
    """
    if not runs:
        raise EfficiencyConfigError("median_metrics requires at least one run")
    recomputed = [recompute_derived_metrics(_copy(r)) for r in runs]
    base = recomputed[0]
    values: dict[str, Any] = {}
    for key in _NUMERIC_KEYS:
        vals = [float(getattr(r, key)) for r in recomputed]
        median = _median_value(vals)
        original = getattr(base, key)
        values[key] = int(median) if isinstance(original, int) else round(median, 6)

    statuses = {str(r.status).strip().upper() for r in recomputed}
    status = "PASS" if statuses <= set(PASS_VERDICTS) and len(statuses) == 1 else "MIXED"
    values.update(
        run_id=f"median_{base.run_id}",
        status=status,
        single_slot_valid=all(bool(r.single_slot_valid) for r in recomputed),
        started_at=base.started_at,
        ended_at=base.ended_at,
        trace_id=base.trace_id,
        cpu_avg_percent=_median_or_none([r.cpu_avg_percent for r in recomputed]),
        memory_peak_gb=_median_or_none([r.memory_peak_gb for r in recomputed]),
        gpu_peak_gb=_median_or_none([r.gpu_peak_gb for r in recomputed]),
    )
    return recompute_derived_metrics(RunMetrics(**values))


def _median_or_none(values: list[float | None]) -> float | None:
    present = [v for v in values if v is not None]
    return round(_median_value(present), 6) if present else None


def _copy(metrics: RunMetrics) -> RunMetrics:
    """Cópia rasa (RunMetrics é um dataclass mutável sem referências aninhadas)."""
    return RunMetrics(**{f.name: getattr(metrics, f.name) for f in fields(RunMetrics)})


# ---------------------------------------------------------------------------
# C. Ingestão: `opencode session export` + cross-check OTLP
# ---------------------------------------------------------------------------


def _num(value: Any) -> float:
    """Float finito a partir de JSON, ou 0.0 quando inutilizável."""
    try:
        result = float(value)
    except (TypeError, ValueError):
        return 0.0
    return result if result == result and abs(result) != float("inf") else 0.0


def _tokens(message: dict[str, Any]) -> dict[str, Any]:
    tokens = message.get("tokens")
    return tokens if isinstance(tokens, dict) else {}


def _cache_read(tokens: dict[str, Any]) -> int:
    cache = tokens.get("cache")
    if not isinstance(cache, dict):
        return 0
    return int(_num(cache.get("read")))


def _relative_ratio(actual: float, expected: float) -> float:
    if expected <= 0:
        return 0.0 if actual == 0 else 1.0
    return abs(actual - expected) / expected


def metrics_from_opencode_export(
    export_data: dict[str, Any],
    trace_metrics: RunMetrics | None = None,
    hint_warnings_data: dict[str, Any] | list[Any] | None = None,
) -> RunMetrics:
    """Converte um `opencode session export` em `RunMetrics`.

    A export é a fonte primária; `trace_metrics` (OTLP) fornece `hints_claimed`
    e serve de cross-check informativo. `hint_warnings_data` também é apenas
    cross-check: filtrado por `session_id` e com chaves `hotspot|` excluídas.
    O campo informativo `hint_delivery_gaps` é anexado ao resultado.
    """
    if not isinstance(export_data, dict):
        raise EfficiencyConfigError("opencode export must be a JSON object")
    info = export_data.get("info") if isinstance(export_data.get("info"), dict) else {}
    messages = export_data.get("messages")
    if not isinstance(messages, list):
        raise EfficiencyConfigError("opencode export has no messages list")

    tokens_in = 0
    tokens_out = 0
    tokens_reasoning = 0
    tokens_cache_read = 0
    llm_calls = 0
    tool_calls = 0
    tool_failed = 0
    read_calls = 0
    full_reads = 0
    range_reads = 0
    explore_before_edit = 0
    seen_edit = False
    latencies: list[float] = []

    for message in messages:
        if not isinstance(message, dict):
            continue
        msg_info = message.get("info") if isinstance(message.get("info"), dict) else {}
        role = str(msg_info.get("role") or message.get("type") or "")
        if role != "assistant":
            continue
        llm_calls += 1
        tokens = _tokens(message)
        tokens_in += int(_num(tokens.get("input")))
        tokens_out += int(_num(tokens.get("output")))
        tokens_reasoning += int(_num(tokens.get("reasoning")))
        tokens_cache_read += _cache_read(tokens)
        raw_time = msg_info.get("time") if isinstance(msg_info.get("time"), dict) else message.get("time")
        time = raw_time if isinstance(raw_time, dict) else {}
        start = _num(time.get("created"))
        end = _num(time.get("updated") or time.get("completed"))
        if end > start:
            latencies.append(end - start)

        parts = message.get("parts") if isinstance(message.get("parts"), list) else message.get("content")
        if not isinstance(parts, list):
            continue
        for part in parts:
            if not isinstance(part, dict) or part.get("type") != "tool":
                continue
            tool = str(part.get("tool") or part.get("name") or "").strip().lower()
            state = part.get("state") if isinstance(part.get("state"), dict) else {}
            tool_calls += 1
            status = str(state.get("status") or "").strip().lower()
            if status in ("error", "failed"):
                tool_failed += 1
            t = state.get("time") if isinstance(state.get("time"), dict) else {}
            start_ms = _num(t.get("start"))
            end_ms = _num(t.get("end"))
            if end_ms > start_ms:
                latencies.append(end_ms - start_ms)

            if tool in ("read", "view_file"):
                read_calls += 1
                args = state.get("input") if isinstance(state.get("input"), dict) else {}
                is_range = args.get("limit") is not None or (
                    isinstance(args.get("offset"), (int, float)) and _num(args.get("offset")) > 0
                )
                if is_range:
                    range_reads += 1
                else:
                    full_reads += 1
            if not seen_edit:
                if tool in MUTATING_TOOLS:
                    seen_edit = True
                elif tool in EXPLORE_TOOLS:
                    explore_before_edit += 1

    hints_claimed = trace_metrics.hints_claimed if trace_metrics is not None else 0
    hints_delivered = 0 if trace_metrics is None else trace_metrics.hints_delivered
    # Fonte autoritativa (spec §3.3.B.2): gaps = max(0, claimed - delivered).
    hint_delivery_gaps = max(0, hints_claimed - hints_delivered)
    # Cross-check informativo das warnings (filtradas por session_id, sem `hotspot|`).
    hint_warning_gaps = _hint_delivery_gaps(hint_warnings_data, str(info.get("id") or ""))
    info_time = info.get("time") if isinstance(info.get("time"), dict) else {}
    export_start = _num(info_time.get("created"))
    export_end = _num(info_time.get("updated"))
    duration_ms = int(max(0.0, export_end - export_start)) if export_end > export_start else 0

    def _percentile(q: float) -> float:
        if not latencies:
            return 0.0
        ordered = sorted(latencies)
        pos = (len(ordered) - 1) * q
        lo = int(pos)
        hi = min(lo + 1, len(ordered) - 1)
        return round(ordered[lo] + (ordered[hi] - ordered[lo]) * (pos - lo), 3)

    metrics = RunMetrics(
        run_id=str(info.get("id") or "export"),
        trace_id="export",
        status="PASS",
        duration_ms=duration_ms,
        tool_calls_total=tool_calls,
        tool_calls_failed=tool_failed,
        tool_call_success_rate=round(1.0 - tool_failed / tool_calls, 6) if tool_calls else 1.0,
        hook_allows=0,
        hook_denies=0,
        deny_rate=0.0,
        llm_calls=llm_calls,
        tokens_input=tokens_in,
        tokens_output=tokens_out,
        tokens_total=tokens_in + tokens_out,
        token_efficiency=round(tokens_out / max(1, tool_calls), 6),
        latency_p50_ms=_percentile(0.50),
        latency_p95_ms=_percentile(0.95),
        latency_p99_ms=_percentile(0.99),
        cost_cents=0,
        cpu_avg_percent=None,
        memory_peak_gb=None,
        gpu_peak_gb=None,
        single_slot_valid=True,
        started_at=str((info.get("time") or {}).get("created") or ""),
        ended_at=str((info.get("time") or {}).get("updated") or ""),
        tokens_reasoning=tokens_reasoning,
        tokens_cache_read=tokens_cache_read,
        read_calls=read_calls,
        full_reads=full_reads,
        range_reads=range_reads,
        explore_before_edit=explore_before_edit,
        hints_claimed=hints_claimed,
        hints_delivered=hints_delivered,
        hints_search=0,
        hints_edit=0,
    )
    recompute_derived_metrics(metrics)
    # Campos informativos (não fazem parte de RunMetrics — anexados dinamicamente).
    metrics.hint_delivery_gaps = hint_delivery_gaps
    metrics.hint_warning_gaps = hint_warning_gaps
    metrics.hint_parity = _export_parity(metrics, trace_metrics)
    return metrics


def _hint_delivery_gaps(data: dict[str, Any] | list[Any] | None, session_id: str) -> int:
    """Conta gaps de entrega de hints para a sessão, excluindo chaves `hotspot|`."""
    if not data:
        return 0
    entries: list[Any]
    if isinstance(data, dict):
        entries = data.get(session_id, []) if session_id in data else list(data.values())
    else:
        entries = data
    gaps = 0
    for entry in entries:
        if isinstance(entry, dict):
            if any(str(k).startswith("hotspot|") for k in entry):
                continue
            if str(entry.get("session_id") or "") and str(entry.get("session_id")) != session_id:
                continue
            if entry.get("delivered") is False or entry.get("gap") is True:
                gaps += 1
        elif isinstance(entry, str) and not entry.startswith("hotspot|"):
            gaps += 1
    return gaps


def _export_parity(actual: RunMetrics, trace: RunMetrics | None) -> dict[str, float]:
    """Relative deltas between export-derived metrics and OTLP spans (informational)."""
    if trace is None:
        return {}
    keys = (
        "active_tokens",
        "tokens_input",
        "tokens_output",
        "duration_ms",
        "tool_calls_total",
        "explore_before_edit",
    )
    return {key: round(_relative_ratio(getattr(actual, key), getattr(trace, key)), 6) for key in keys}


# ---------------------------------------------------------------------------
# D. Veredito trifásico
# ---------------------------------------------------------------------------


def _regression(actual: float, expected: float, *, tol_pct: float, ratio_abs_tol: float, slack: int = 0) -> bool:
    """True when `actual` exceeds the expected ceiling (lower-is-better metric)."""
    if expected <= 0:
        return actual > 0 and actual > slack
    ceiling = max(expected * (1.0 + tol_pct / 100.0), expected + slack)
    return actual > ceiling + (ratio_abs_tol if expected <= 1 else 0.0)


def evaluate_efficiency_gate(
    median: RunMetrics,
    baseline: dict[str, Any],
    *,
    hint_delivery_gaps: int = 0,
    flagged: int = 0,
    gate_mode: str | None = None,
    enforce_no_harness: bool = False,
    total_runs: int = 0,
    telemetry_ok: bool | None = None,
) -> dict[str, Any]:
    """Avalia o gate trifásico e devolve um relatório serializável.

    Fases: (1) invariantes do run mediano; (2) detecção de outliers de cache
    eviction (`INCONCLUSIVE`); (3) ratchet contra `current_ratchet` e comparação
    informativa/bloqueante contra `no_harness`.
    """
    policy = baseline["policy"]
    arms = baseline["arms"]
    tol = float(policy["tolerance_pct"])
    ratio_tol = float(policy["ratio_abs_tol"])
    floor = float(policy["cache_eviction_floor"])
    slack = int(policy["small_count_slack"])
    mode = gate_mode or str(policy["gate_mode"])
    n = total_runs or 1
    warnings: list[str] = []
    regressions: list[str] = []
    is_telemetry_ok = telemetry_complete(median) if telemetry_ok is None else telemetry_ok

    # Fase 1 — invariantes fail-closed do run mediano.
    if median.status not in PASS_VERDICTS:
        regressions.append("median.status")
    if not is_telemetry_ok:
        regressions.append("telemetry_complete")
    if not median.single_slot_valid:
        regressions.append("single_slot_valid")
    if median.hints_delivered < 1:
        regressions.append("hints_delivered_floor")
    if hint_delivery_gaps != 0:
        regressions.append("hint_delivery_gaps")
    if n < int(policy["min_runs"]):
        warnings.append(f"min_runs: {n} < {policy['min_runs']} (advisory)")

    # Fase 2 — outliers de cache eviction (nunca descartados em silêncio).
    cache_inconclusive = flagged >= 2 or median.cache_hit_ratio < floor
    if cache_inconclusive:
        warnings.append(
            f"cache_eviction: flagged={flagged}/{n}, median_ratio={median.cache_hit_ratio:.4f} < floor={floor}"
        )

    # Fase 3a — comparação contra no_harness (bloqueia apenas em `enforced`).
    no_harness = arms["no_harness"]
    no_harness_deltas: dict[str, float] = {}
    for key in ("active_tokens", "duration_ms", "tool_calls_total", "explore_before_edit"):
        expected = no_harness.get(key)
        if expected is None:
            continue
        actual = float(getattr(median, key, 0))
        delta = round(_relative_ratio(actual, float(expected)), 6)
        no_harness_deltas[key] = delta
        worse = _regression(actual, float(expected), tol_pct=tol, ratio_abs_tol=ratio_tol)
        if mode == "advisory_until_n3_arms":
            if worse:
                warnings.append(f"no_harness.{key}: {actual} > {expected} (advisory)")
        elif enforce_no_harness and worse:
            regressions.append(f"no_harness.{key}")

    # Fase 3b — ratchet contra current_ratchet (apenas chaves não-null).
    ratchet = arms["current_ratchet"]
    ratchet_deltas: dict[str, Any] = {}
    for key, expected in ratchet.items():
        if expected is None or not hasattr(median, key):
            continue
        actual = getattr(median, key)
        if key in ("status", "single_slot_valid"):
            ok = actual == expected
            ratchet_deltas[key] = {"expected": expected, "actual": actual, "within": ok}
            if not ok:
                regressions.append(f"current_ratchet.{key}")
            continue
        if isinstance(expected, bool) or not isinstance(expected, (int, float)):
            continue
        if key in RATIO_METRICS:
            ok = float(actual) >= float(expected) - ratio_tol
            ratchet_deltas[key] = {"expected": expected, "actual": actual, "within": ok}
            if not ok:
                regressions.append(f"current_ratchet.{key}")
            continue
        # hints_search / hints_edit são informativos no ratchet.
        if key in ("hints_search", "hints_edit"):
            ratchet_deltas[key] = {"expected": expected, "actual": actual, "informational": True}
            continue
        if key == "hints_delivered":
            # Piso duro substitui a comparação one-sided do compare_golden.
            ok = float(actual) >= 1.0
            ratchet_deltas[key] = {"expected": expected, "actual": actual, "within": ok, "floor": 1}
            continue
        local_slack = slack if key in ("explore_before_edit", "full_reads") else 0
        ok = not _regression(float(actual), float(expected), tol_pct=tol, ratio_abs_tol=ratio_tol, slack=local_slack)
        ratchet_deltas[key] = {"expected": expected, "actual": actual, "within": ok}
        if not ok:
            regressions.append(f"current_ratchet.{key}")

    # Veredito final: INCONCLUSIVE tem precedência sobre FAIL quando não há regressão dura.
    if cache_inconclusive:
        verdict = "INCONCLUSIVE"
    elif regressions:
        verdict = "FAIL"
    else:
        verdict = "PASS"
    report = {
        "verdict": verdict,
        "median": {f.name: getattr(median, f.name) for f in fields(RunMetrics)},
        "runs": n,
        "flagged_cache_outliers": flagged,
        "hint_delivery_gaps": hint_delivery_gaps,
        "gate_mode": mode,
        "policy": policy,
        "invariants": {
            "status": median.status,
            "telemetry_complete": is_telemetry_ok,
            "single_slot_valid": median.single_slot_valid,
            "hints_delivered_floor": median.hints_delivered >= 1,
            "hint_delivery_gaps_zero": hint_delivery_gaps == 0,
        },
        "no_harness": {"deltas": no_harness_deltas, "enforced": mode == "enforced" and enforce_no_harness},
        "current_ratchet": ratchet_deltas,
        "warnings": warnings,
        "regressions": regressions,
        "rebase_eligible": (
            verdict == "PASS"
            and n >= int(policy["min_runs"])
            and not flagged
            and all(
                d.get("within", True)
                for d in ratchet_deltas.values()
                if isinstance(d, dict) and not d.get("informational")
            )
        ),
    }
    return report


def print_rebase_patch(median: RunMetrics, baseline: dict[str, Any]) -> None:
    """Imprime (sem escrever) um patch sugerido para `current_ratchet`."""
    keys = (
        "active_tokens",
        "tokens_input",
        "tokens_output",
        "tokens_reasoning",
        "tokens_cache_read",
        "cache_hit_ratio",
        "duration_ms",
        "llm_calls",
        "tool_calls_total",
        "explore_before_edit",
        "full_reads",
        "range_reads",
        "hints_claimed",
        "hints_delivered",
        "hints_search",
        "hints_edit",
        "status",
        "single_slot_valid",
    )
    patch = {
        "arms": {
            "current_ratchet": {
                "runs": 1,
                "source": baseline["arms"]["current_ratchet"]["source"],
                **{k: getattr(median, k) for k in keys},
            }
        }
    }
    print(json.dumps(patch, indent=2, sort_keys=True))


# ---------------------------------------------------------------------------
# E. CLI offline (determinística) + modo live (worktree descartável)
# ---------------------------------------------------------------------------


def _runs_from_dir(runs_dir: Path, cache_floor: float) -> tuple[list[RunMetrics], int, int]:
    """Carrega runs de um diretório offline; devolve (runs, flagged, lido)."""
    export_files = sorted(runs_dir.glob("**/session_export.json"))
    runs: list[RunMetrics] = []
    flagged = 0
    for path in export_files:
        export = _read_json(path)
        trace_path = path.with_name("trace_metrics.json")
        trace = None
        if trace_path.is_file():
            raw = _read_json(trace_path)
            if isinstance(raw, dict):
                trace = RunMetrics(**{f.name: raw[f.name] for f in fields(RunMetrics) if f.name in raw})
        warn_path = path.with_name("hint_warnings.json")
        warnings_data = _read_json(warn_path) if warn_path.is_file() else None
        run = metrics_from_opencode_export(export, trace, warnings_data)
        runs.append(run)
        if run.cache_hit_ratio < cache_floor:
            flagged += 1
    return runs, flagged, len(export_files)


@contextmanager
def _disposable_alti_worktree(alti_repo: Path, base_commit: str) -> Iterator[Path]:
    """Cria worktree git descartável e destacada em `base_commit`, fora de
    `protected_paths`, e a remove sempre (mesmo em caso de erro) no `finally`.

    O diretório temporário é criado via `tempfile.mkdtemp()` no diretório
    temporário do sistema (nunca em `~/.orca/workspaces/alti` ou em
    `~/.orca/workspaces/agent-harness`), garantindo isolamento Bronze.
    """
    repo = alti_repo.resolve()
    if not (repo / ".git").exists():
        raise EfficiencyConfigError(f"alti repo has no .git: {repo}")
    tmp_root = Path(tempfile.mkdtemp(prefix="alti_efficiency_"))
    worktree = tmp_root / "alti"
    try:
        subprocess.run(
            ["git", "worktree", "add", "--detach", str(worktree), base_commit],
            cwd=repo,
            check=True,
            capture_output=True,
            text=True,
        )
        yield worktree
    except (OSError, subprocess.CalledProcessError) as exc:
        raise EfficiencyConfigError(f"cannot create disposable worktree at {base_commit}: {exc}") from exc
    finally:
        subprocess.run(
            ["git", "worktree", "remove", "--force", str(worktree)],
            cwd=repo,
            capture_output=True,
            text=True,
        )
        shutil.rmtree(tmp_root, ignore_errors=True)


def _live_runs(
    alti_repo: Path,
    base_commit: str,
    runs_dir: Path,
    cache_floor: float,
) -> tuple[list[RunMetrics], int, int]:
    """Modo live: coleta `opencode session export` em worktree descartável.

    O coletor é o comando configurável `HKIT_EFFICIENCY_COLLECTOR` (por padrão
    `opencode session export`), executado na raiz da worktree com `--output`
    apontando para `runs_dir`. Nenhuma sessão é lida de `protected_paths`.
    """
    collector = os.environ.get("HKIT_EFFICIENCY_COLLECTOR", "opencode session export").split()
    if not collector:
        raise EfficiencyConfigError("HKIT_EFFICIENCY_COLLECTOR is empty")
    with _disposable_alti_worktree(alti_repo, base_commit) as worktree:
        runs_dir.mkdir(parents=True, exist_ok=True)
        try:
            subprocess.run(
                [*collector, "--output", str(runs_dir)],
                cwd=worktree,
                check=True,
                capture_output=True,
                text=True,
            )
        except (OSError, subprocess.CalledProcessError) as exc:
            raise EfficiencyConfigError(f"live session collector failed: {exc}") from exc
        return _runs_from_dir(runs_dir, cache_floor)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Camada 2B — gate de eficiência ratchet")
    parser.add_argument("--baseline", type=Path, default=BASELINE_PATH)
    parser.add_argument("--evaluate-runs-dir", type=Path, help="Diretório offline com session_export.json por run")
    parser.add_argument("--export", type=Path, help="Um único session export JSON (paridade)")
    parser.add_argument("--trace-metrics", type=Path, help="RunMetrics OTLP serializado para cross-check")
    parser.add_argument("--live", action="store_true", help="Coleta de sessão ao vivo (worktree descartável)")
    parser.add_argument("--alti-repo", type=Path, help="Path do repo alti (default: provenance/target_repo)")
    parser.add_argument("--base-commit", help="Commit destacado do alti (default: provenance/base_commit)")
    parser.add_argument("--gate-mode", choices=("advisory_until_n3_arms", "enforced"), default=None)
    parser.add_argument("--enforce-no-harness", action="store_true")
    parser.add_argument("--print-rebase-patch", action="store_true")
    parser.add_argument("--output", type=Path, help="Escreve o relatório JSON neste caminho")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        baseline = load_efficiency_baseline(args.baseline)
    except EfficiencyConfigError as exc:
        print(f"efficiency_eval: config error: {exc}", file=sys.stderr)
        return 2

    try:
        if args.export is not None:
            trace = None
            if args.trace_metrics is not None:
                raw = _read_json(args.trace_metrics)
                trace = RunMetrics(**{f.name: raw[f.name] for f in fields(RunMetrics) if f.name in raw})
            run = metrics_from_opencode_export(_read_json(args.export), trace)
            runs = [run]
            flagged = int(run.cache_hit_ratio < float(baseline["policy"]["cache_eviction_floor"]))
        elif args.evaluate_runs_dir is not None:
            runs, flagged, _ = _runs_from_dir(args.evaluate_runs_dir, float(baseline["policy"]["cache_eviction_floor"]))
        elif args.live:
            floor = float(baseline["policy"]["cache_eviction_floor"])
            alti_repo = args.alti_repo or Path("/Users/shibuka/Projetos/alti")
            base_commit = args.base_commit or str(baseline["provenance"]["base_commit"])
            runs, flagged, _ = _live_runs(
                alti_repo,
                base_commit,
                ROOT / ".storage" / "harness" / "runs",
                floor,
            )
        else:
            print("efficiency_eval: use --evaluate-runs-dir, --export, or --live", file=sys.stderr)
            return 2
    except EfficiencyConfigError as exc:
        print(f"efficiency_eval: infra error: {exc}", file=sys.stderr)
        return 2

    if not runs:
        print("efficiency_eval: no runs found", file=sys.stderr)
        return 2

    median = median_metrics(runs)
    gaps = max(0, int(getattr(runs[0], "hint_delivery_gaps", 0)))
    report = evaluate_efficiency_gate(
        median,
        baseline,
        hint_delivery_gaps=gaps,
        flagged=flagged,
        gate_mode=args.gate_mode,
        enforce_no_harness=args.enforce_no_harness,
        total_runs=len(runs),
        telemetry_ok=all(telemetry_complete(r) for r in runs),
    )
    serialized = json.dumps(report, indent=2, sort_keys=True)
    if args.output is not None:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(serialized + "\n", encoding="utf-8")
    if args.print_rebase_patch and report["rebase_eligible"]:
        print_rebase_patch(median, baseline)
    print(f"VERDICT: {report['verdict']}")
    print(serialized)
    return 0 if report["verdict"] == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
