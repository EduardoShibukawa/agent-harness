# WS2: hkit Run Commands + Trace Correlation

> **Status (verified 2026-11): implemented and smoke-tested.** `hkit run start/end`
> works end to end; `run end` fails closed (exit 1, `status: FAIL`) when no
> `hkit verify` receipt exists for the repo (`--receipt-repo`). Note: `run end`
> resolves traces via `--runs-root` (default `.storage/harness/runs`), so a run
> started with `--output <dir>` outside that root needs `--runs-root <dir>`.

## Objetivo
- Implementar `hkit run start/end` completo
- Correlação de spans por `run_id` = `trace_id`
- Agregação: hook events, tool calls, LLM calls, verify, resource profile
- Output: `verdict.json` + `resource_profile.json` + `summary.md`

## Entregáveis
- [x] `hkit run start` cria `.storage/harness/runs/<run_id>/` + meta.json
- [x] `hkit run end` lê trace.otlp.json, computa métricas, escreve verdict (+ `summary.md`, `resource_profile.json`)
- [x] Métricas: success_rate, token_usage, deny_count, latency_p95, gpu_peak_gb (gpu é `0.0` — ptop não expõe probe de GPU no macOS)
- [x] Integração com `hkit verify --diff` receipt (fail-closed: sem receipt ⇒ verdict FAIL)
- [x] CLI flags: `--agent`, `--worktree`, `--model`, `--budget-cents`

## Arquivos a modificar/criar
- crates/hkit-cli/src/run.rs (implementação completa)
- crates/hkit-core/src/correlate.rs (novo - correlação de spans por run_id)
- crates/hkit-core/src/metrics.rs (novo - computação de métricas do trace)
- crates/hkit-cli/src/main.rs (registrar subcommand run)

## Estrutura de Dados

### meta.json (criado no start)
```json
{
  "run_id": "run_abc123",
  "trace_id": "00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01",
  "spec": "Task description...",
  "agent": "opencode",
  "worktree": "alti-mvp1",
  "model": "qwen3:8b-flash-free",
  "budget_cents": 5000,
  "started_at": "2026-11-22T10:00:00Z",
  "traceparent": "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
  "tracestate": "orca.worktree=alti-mvp1,orca.agent=opencode,orca.run_id=run_abc123"
}
```

### verdict.json (criado no end)
```json
{
  "run_id": "run_abc123",
  "status": "PASS|FAIL",
  "duration_ms": 123456,
  "metrics": {
    "success_rate": 1.0,
    "tool_calls_total": 42,
    "tool_calls_failed": 0,
    "hook_denies": 3,
    "hook_allows": 39,
    "llm_calls": 15,
    "tokens_input": 125000,
    "tokens_output": 32000,
    "cost_cents": 0,
    "latency_p50_ms": 1200,
    "latency_p95_ms": 4500,
    "gpu_peak_gb": 0.0,
    "cpu_avg_percent": 45.2,
    "memory_peak_gb": 2.1
  },
  "receipt": {
    "verdict": "PASS",
    "tests_run": 5,
    "tests_passed": 5,
    "receipt_hash": "blake3:..."
  },
  "resource_profile": {
    "cpu_utilization_percent": 45.2,
    "memory_rss_gb": 2.1,
    "gpu_vram_gb": 0.0,
    "single_slot_valid": true
  }
}
```

## Correlação de Spans (correlate.rs)
```rust
// Agrupa spans por trace_id = run_id
// Para cada span, extrai atributos relevantes
// Computa métricas agregadas
// Detecta anomalias: spans órfãos, ciclos, gaps de tempo
```

## Métricas Derivadas
| Métrica | Fórmula |
|---------|---------|
| `success_rate` | spans com status OK / total spans |
| `deny_rate` | hook_denies / (hook_denies + hook_allows) |
| `token_efficiency` | tokens_output / (tool_calls_total + 1) |
| `cost_per_task` | cost_cents / 1 (por run) |
| `latency_p95` | percentil 95 de duração de spans `llm.call` |

## Integração com hkit verify
- Lê `.storage/receipts/latest.json` no worktree
- Anexa receipt info ao verdict
- Falha se receipt verdict != PASS

## Critérios de Aceite
- [x] `hkit run start` → cria run_id, meta.json, injeta traceparent no env
- [x] `hkit run end` → lê trace.otlp.json, gera verdict.json correto
- [x] Métricas batem com contagem manual de spans no trace
- [x] `hkit run end` falha se receipt hkit != PASS (verificado: exit 1, `status: FAIL`)
- [x] Output JSON válido, schema consistente