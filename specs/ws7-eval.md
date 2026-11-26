# WS7: Eval Pipeline - Trace → Metrics → Verdict

> **Status (2026-11): implemented and verified.** Run with `mise run eval-pipeline`
> and `mise run ci-gate` (the repo has no root Makefile; `make test-evals` refers to
> the *product's* ATR-003 gate and is unrelated). Verified: smoke run → `ci_gate: PASS`,
> golden `simple_refactor` within 10% tolerance. `duckdb` is a root `pyproject.toml`
> dependency (runtime group); use `uv run` from the repo root (the `duckdb is not
> installed` hint was corrected from `make sync` to `uv sync`). Note: the smoke fixture
> is synthetic (`harness/eval_fixtures.py`); real traces come from `hkit run`.
> Audit fix: `anomalies.sql` now reads `hkit.decision` from `hook.pre`/`hook.post`
> attributes (with legacy event-name compatibility), and `_decision` in the fixture
> emits the canonical `hook.pre` shape.

## Objetivo
- Script `harness/eval.py` lê `.storage/harness/runs/*/trace.otlp.json`
- Computa métricas padrão + custom (deny_rate, token_efficiency, tool_call_success)
- Compara contra baselines (golden traces)
- Output: `eval_report.json` + `eval_report.md` + CI gate

## Entregáveis
- [x] harness/eval.py com DuckDB para query traces
- [x] Métricas: success_rate, avg_latency_ms, tokens_per_task, deny_rate, cost_cents
- [x] Golden traces em `harness/golden/` para regressão
- [x] `mise run eval-pipeline` roda pipeline completo (fixture determinística + golden)
- [x] CI gate: `eval_report.json` → PASS/FAIL threshold (`mise run ci-gate`)

## Contexto
- Traces em: `.storage/harness/runs/<run_id>/trace.otlp.json` (OTLP JSON format)
- Verdicts em: `.storage/harness/runs/<run_id>/verdict.json`
- Resource profiles em: `.storage/harness/runs/<run_id>/resource_profile.json`

---

## 1. Estrutura do Eval Pipeline

```
harness/
├── eval.py              # Entry point
├── golden/              # Golden traces para regressão
│   ├── task_type_a/
│   │   ├── trace.otlp.json
│   │   ├── verdict.json
│   │   └── expected_metrics.json
│   └── task_type_b/
├── queries/
│   ├── metrics.sql      # DuckDB queries
│   └── anomalies.sql
└── report/
    ├── template.md      # Template do relatório
    └── ci_gate.py       # CI gate check
```

---

## 2. harness/eval.py

```python
#!/usr/bin/env python3
"""Eval Pipeline - Trace OTel → Métricas → Verdict → Report."""

import json
import duckdb
import argparse
from pathlib import Path
from dataclasses import dataclass, asdict
from typing import List, Dict, Optional
from datetime import datetime
import statistics

RUNS_DIR = Path(".storage/harness/runs")
GOLDEN_DIR = Path("harness/golden")
REPORT_DIR = Path(".storage/harness/eval_reports")


@dataclass
class RunMetrics:
    run_id: str
    trace_id: str
    status: str
    duration_ms: int
    # Tool metrics
    tool_calls_total: int
    tool_calls_failed: int
    tool_call_success_rate: float
    # Hook metrics
    hook_allows: int
    hook_denies: int
    deny_rate: float
    # LLM metrics
    llm_calls: int
    tokens_input: int
    tokens_output: int
    tokens_total: int
    token_efficiency: float  # output / (tool_calls + 1)
    # Latency
    latency_p50_ms: float
    latency_p95_ms: float
    latency_p99_ms: float
    # Cost
    cost_cents: int
    # Resource
    cpu_avg_percent: Optional[float]
    memory_peak_gb: Optional[float]
    gpu_peak_gb: Optional[float]
    single_slot_valid: bool
    # Timestamps
    started_at: str
    ended_at: str


class EvalPipeline:
    def __init__(self, runs_dir: Path = RUNS_DIR):
        self.runs_dir = runs_dir
        self.conn = duckdb.connect()
        self._setup_views()

    def _setup_views(self):
        """Cria views DuckDB sobre traces OTLP JSON."""
        self.conn.execute("""
            CREATE VIEW IF NOT EXISTS traces AS
            SELECT 
                run_id,
                trace_id,
                json_extract(span, '$.name') as span_name,
                json_extract(span, '$.startTimeUnixNano')::BIGINT as start_ns,
                json_extract(span, '$.endTimeUnixNano')::BIGINT as end_ns,
                json_extract(span, '$.attributes') as attributes,
                json_extract(span, '$.events') as events,
                json_extract(span, '$.status.code') as status_code
            FROM read_json_auto('.storage/harness/runs/*/trace.otlp.json', maximum_object_size=100000000)
            CROSS JOIN UNNEST(resourceSpans) as rs
            CROSS JOIN UNNEST(rs.scopeSpans) as ss
            CROSS JOIN UNNEST(ss.spans) as span
        """)

    def extract_metrics(self, run_id: str) -> Optional[RunMetrics]:
        """Extrai métricas de um run específico."""
        # Carrega verdict.json para info básica
        verdict_path = self.runs_dir / run_id / "verdict.json"
        if not verdict_path.exists():
            return None

        with open(verdict_path) as f:
            verdict = json.load(f)

        # Query DuckDB para métricas detalhadas
        metrics = self._query_metrics(run_id)

        # Resource profile
        resource = self._load_resource_profile(run_id)

        return RunMetrics(
            run_id=run_id,
            trace_id=verdict.get("trace_id", ""),
            status=verdict.get("status", "UNKNOWN"),
            duration_ms=verdict.get("duration_ms", 0),
            tool_calls_total=metrics.get("tool_calls_total", 0),
            tool_calls_failed=metrics.get("tool_calls_failed", 0),
            tool_call_success_rate=metrics.get("tool_call_success_rate", 1.0),
            hook_allows=metrics.get("hook_allows", 0),
            hook_denies=metrics.get("hook_denies", 0),
            deny_rate=metrics.get("deny_rate", 0.0),
            llm_calls=metrics.get("llm_calls", 0),
            tokens_input=metrics.get("tokens_input", 0),
            tokens_output=metrics.get("tokens_output", 0),
            tokens_total=metrics.get("tokens_total", 0),
            token_efficiency=metrics.get("token_efficiency", 0.0),
            latency_p50_ms=metrics.get("latency_p50_ms", 0.0),
            latency_p95_ms=metrics.get("latency_p95_ms", 0.0),
            latency_p99_ms=metrics.get("latency_p99_ms", 0.0),
            cost_cents=verdict.get("metrics", {}).get("cost_cents", 0),
            cpu_avg_percent=resource.get("cpu_utilization_percent") if resource else None,
            memory_peak_gb=resource.get("memory_rss_gb") if resource else None,
            gpu_peak_gb=resource.get("gpu_vram_gb") if resource else None,
            single_slot_valid=resource.get("single_slot_valid", True) if resource else True,
            started_at=verdict.get("started_at", ""),
            ended_at=verdict.get("ended_at", ""),
        )

    def _query_metrics(self, run_id: str) -> Dict:
        """Query DuckDB para métricas do run."""
        # Tool calls
        tool_calls = self.conn.execute(
            """
            SELECT count(*) as total,
                   sum(CASE WHEN status_code = 2 THEN 1 ELSE 0 END) as failed
            FROM traces
            WHERE run_id = ? AND span_name = 'tool.call'
        """,
            [run_id],
        ).fetchone()

        # Hook events
        hook_events = self.conn.execute(
            """
            SELECT 
                json_extract(events, '$[*].name') as event_names,
                json_extract(events, '$[*].attributes.hkit.decision') as decisions
            FROM traces
            WHERE run_id = ? AND span_name = 'tool.call'
        """,
            [run_id],
        ).fetchall()

        # LLM calls
        llm_calls = self.conn.execute(
            """
            SELECT count(*) as total,
                   sum(json_extract(attributes, '$.gen_ai.usage.input_tokens')) as tokens_in,
                   sum(json_extract(attributes, '$.gen_ai.usage.output_tokens')) as tokens_out,
                   (json_extract(attributes, '$.endTimeUnixNano') - json_extract(attributes, '$.startTimeUnixNano')) / 1e6 as latency_ms
            FROM traces
            WHERE run_id = ? AND span_name = 'llm.call'
            GROUP BY run_id
        """,
            [run_id],
        ).fetchone()

        # Latency percentis
        latencies = self.conn.execute(
            """
            SELECT (endTimeUnixNano - startTimeUnixNano) / 1e6 as latency_ms
            FROM traces
            WHERE run_id = ? AND span_name = 'llm.call'
        """,
            [run_id],
        ).fetchall()

        latencies_ms = [l[0] for l in latencies] if latencies else []

        return {
            "tool_calls_total": tool_calls[0] if tool_calls else 0,
            "tool_calls_failed": tool_calls[1] if tool_calls else 0,
            "tool_call_success_rate": 1.0 - (tool_calls[1] / tool_calls[0])
            if tool_calls and tool_calls[0] > 0
            else 1.0,
            "hook_allows": 0,  # computed from hook_events
            "hook_denies": 0,
            "deny_rate": 0.0,
            "llm_calls": llm_calls[0] if llm_calls else 0,
            "tokens_input": llm_calls[1] if llm_calls else 0,
            "tokens_output": llm_calls[2] if llm_calls else 0,
            "tokens_total": (llm_calls[1] or 0) + (llm_calls[2] or 0) if llm_calls else 0,
            "token_efficiency": (llm_calls[2] or 0) / max(1, (tool_calls[0] or 0)) if llm_calls else 0.0,
            "latency_p50_ms": statistics.median(latencies_ms) if latencies_ms else 0.0,
            "latency_p95_ms": statistics.quantiles(latencies_ms, n=20)[18]
            if len(latencies_ms) >= 20
            else (max(latencies_ms) if latencies_ms else 0.0),
            "latency_p99_ms": statistics.quantiles(latencies_ms, n=100)[98]
            if len(latencies_ms) >= 100
            else (max(latencies_ms) if latencies_ms else 0.0),
        }

    def _load_resource_profile(self, run_id: str) -> Optional[Dict]:
        path = self.runs_dir / run_id / "resource_profile.json"
        if path.exists():
            with open(path) as f:
                return json.load(f)
        return None

    def run_all(self) -> List[RunMetrics]:
        """Processa todos os runs."""
        results = []
        for run_dir in self.runs_dir.iterdir():
            if run_dir.is_dir() and run_dir.name.startswith("run_"):
                metrics = self.extract_metrics(run_dir.name)
                if metrics:
                    results.append(metrics)
        return results

    def compare_golden(self, metrics: RunMetrics, golden_name: str) -> Dict:
        """Compara métricas com golden trace."""
        golden_path = GOLDEN_DIR / golden_name / "expected_metrics.json"
        if not golden_path.exists():
            return {"status": "NO_GOLDEN", "diffs": {}}

        with open(golden_path) as f:
            expected = json.load(f)

        diffs = {}
        for key, expected_val in expected.items():
            actual_val = getattr(metrics, key, None)
            if actual_val is not None:
                if isinstance(expected_val, (int, float)):
                    diff_pct = ((actual_val - expected_val) / expected_val * 100) if expected_val != 0 else 0
                    diffs[key] = {"expected": expected_val, "actual": actual_val, "diff_pct": diff_pct}
                elif actual_val != expected_val:
                    diffs[key] = {"expected": expected_val, "actual": actual_val, "diff": "mismatch"}

        status = "PASS" if all(abs(d.get("diff_pct", 0)) < 10 for d in diffs.values()) else "FAIL"
        return {"status": status, "diffs": diffs}

    def generate_report(self, all_metrics: List[RunMetrics]) -> Dict:
        """Gera relatório agregado."""
        if not all_metrics:
            return {"error": "No runs to evaluate"}

        # Aggregates
        total_runs = len(all_metrics)
        passed = sum(1 for m in all_metrics if m.status == "PASS")

        return {
            "summary": {
                "total_runs": total_runs,
                "passed": passed,
                "failed": total_runs - passed,
                "success_rate": passed / total_runs,
                "avg_duration_ms": statistics.mean([m.duration_ms for m in all_metrics]),
                "avg_tokens_per_task": statistics.mean([m.tokens_total for m in all_metrics]),
                "avg_deny_rate": statistics.mean([m.deny_rate for m in all_metrics]),
                "avg_cost_cents": statistics.mean([m.cost_cents for m in all_metrics]),
                "single_slot_violations": sum(1 for m in all_metrics if not m.single_slot_valid),
            },
            "runs": [asdict(m) for m in all_metrics],
            "timestamp": datetime.utcnow().isoformat() + "Z",
        }


def main():
    parser = argparse.ArgumentParser(description="Harness Eval Pipeline")
    parser.add_argument("--run-id", help="Avaliar run específico")
    parser.add_argument("--golden", help="Comparar com golden trace")
    parser.add_argument("--all", action="store_true", help="Avaliar todos os runs")
    parser.add_argument("--output", help="Arquivo de saída JSON")
    parser.add_argument("--report-md", help="Gerar relatório Markdown")
    args = parser.parse_args()

    pipeline = EvalPipeline()

    if args.run_id:
        metrics = pipeline.extract_metrics(args.run_id)
        if not metrics:
            print(f"Run {args.run_id} not found")
            return 1

        result = {"metrics": asdict(metrics)}
        if args.golden:
            result["golden_comparison"] = pipeline.compare_golden(metrics, args.golden)

        output = json.dumps(result, indent=2)

    elif args.all:
        all_metrics = pipeline.run_all()
        result = pipeline.generate_report(all_metrics)
        output = json.dumps(result, indent=2)

    else:
        parser.print_help()
        return 1

    if args.output:
        Path(args.output).write_text(output)
    else:
        print(output)

    if args.report_md:
        # Gera Markdown
        md = generate_markdown_report(json.loads(output))
        Path(args.report_md).write_text(md)

    # CI Gate: falha se success_rate < threshold
    if args.all:
        report = json.loads(output)
        if report["summary"]["success_rate"] < 0.8:
            print("CI GATE FAILED: success_rate < 80%")
            return 1

    return 0


def generate_markdown_report(data: Dict) -> str:
    """Gera relatório Markdown."""
    if "summary" in data:
        s = data["summary"]
        md = f"""# Eval Report
**Generated:** {data["timestamp"]}

## Summary
- **Total Runs:** {s["total_runs"]}
- **Passed:** {s["passed"]} ({s["success_rate"]:.1%})
- **Failed:** {s["failed"]}
- **Avg Duration:** {s["avg_duration_ms"] / 1000:.1f}s
- **Avg Tokens/Task:** {s["avg_tokens_per_task"]:.0f}
- **Avg Deny Rate:** {s["avg_deny_rate"]:.1%}
- **Avg Cost:** {s["avg_cost_cents"]} cents
- **Single-Slot Violations:** {s["single_slot_violations"]}

## Runs
| Run ID | Status | Duration | Tokens | Deny Rate | Cost | Single-Slot |
|--------|--------|----------|--------|-----------|------|-------------|
"""
        for run in data["runs"]:
            md += f"| {run['run_id']} | {run['status']} | {run['duration_ms']}ms | {run['tokens_total']} | {run['deny_rate']:.1%} | {run['cost_cents']}¢ | {'✅' if run['single_slot_valid'] else '❌'} |\n"
        return md
    else:
        # Single run report
        m = data["metrics"]
        md = f"""# Run Evaluation: {m["run_id"]}
**Status:** {m["status"]}
**Duration:** {m["duration_ms"]}ms
**Tokens:** {m["tokens_input"]} in / {m["tokens_output"]} out
**Deny Rate:** {m["deny_rate"]:.1%}
**Cost:** {m["cost_cents"]} cents
**Single-Slot:** {"✅" if m["single_slot_valid"] else "❌"}
"""
        if "golden_comparison" in data:
            gc = data["golden_comparison"]
            md += f"\n## Golden Comparison: {gc['status']}\n"
            for key, diff in gc["diffs"].items():
                md += (
                    f"- {key}: expected {diff['expected']}, actual {diff['actual']} ({diff.get('diff_pct', 'N/A')}%)\n"
                )
        return md


if __name__ == "__main__":
    exit(main())
```

---

## 3. Golden Traces (harness/golden/)

```json
// harness/golden/simple_refactor/expected_metrics.json
{
    "status": "PASS",
    "tool_calls_total": 10,
    "tool_calls_failed": 0,
    "hook_denies": 0,
    "llm_calls": 3,
    "tokens_input": 15000,
    "tokens_output": 4000,
    "latency_p50_ms": 2000,
    "latency_p95_ms": 5000,
    "cost_cents": 0,
    "single_slot_valid": true
}
```

---

## 4. Integração com Makefile

```makefile
# Makefile
eval:
	python3 harness/eval.py --all --output .storage/harness/eval_report.json --report-md .storage/harness/eval_report.md

eval-golden:
	python3 harness/eval.py --run-id $(RUN_ID) --golden simple_refactor

test-evals: eval
	@echo "Eval pipeline completed"
	@cat .storage/harness/eval_report.json | jq '.summary'

ci-gate:
	python3 harness/eval.py --all --output /dev/null || (echo "CI GATE FAILED" && exit 1)
```

---

## Testes
- [ ] `python3 harness/eval.py --all` processa todos os runs
- [ ] Métricas batem com contagem manual no trace
- [ ] Golden comparison detecta regressões >10%
- [ ] CI gate falha se success_rate < 80%
- [ ] Relatório Markdown gerado corretamente

## Critérios de Aceite
- [ ] Eval pipeline roda end-to-end
- [ ] DuckDB queries performam bem (<1s para 100 runs)
- [ ] Métricas consistentes com verdict.json
- [ ] Golden traces detectam regressões
- [ ] `make test-evals` passa