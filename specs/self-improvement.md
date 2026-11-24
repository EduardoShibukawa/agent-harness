# Self-Improvement Loop Spec

> Complementary spec: [`dream-loop.md`](dream-loop.md) covers the Rust-native
> Dream Loop (dreamer → lucid → architect) that produces the verdicts and
> metrics this Python loop evaluates. See also
> [`dream-loop-observability.md`](dream-loop-observability.md) for the metrics/traces.
>
> **Status (2026-11 audit):** Cent AI bulk/dreamer/architect/fast_scout overrides now
> use `cent-ai/hy4-flash-free` (catalog default); `hkit run` records root
> `agent.task` start/end times and recovers the model from `llm.call` spans when
> `meta["model"]` is missing/unknown.

## Objetivo
Implementar um loop de self-improvement contínuo que usa o pipeline de observabilidade (OTel traces → eval pipeline → golden traces) para otimizar automaticamente prompts, estratégias e configurações dos agents.

---

## Pipeline Existente (Base)

| Componente | Status | Localização |
|------------|--------|-------------|
| OTel Core | ✅ | `crates/hkit-core/src/otel.rs` |
| hkit run start/end | ✅ | `crates/hkit-cli/src/run.rs` |
| Receipt gate fail-closed | ✅ | `crates/hkit-cli/src/run.rs` |
| Adapters OTel | ✅ | opencode, Pi, dsh |
| ptop + single-slot gate | ✅ | `crates/hkit-cli/src/ptop.rs` |
| Route (Cent AI/DeepSeek) | ✅ | `crates/hkit-core/src/providers.rs` |
| Eval Pipeline | ✅ | `harness/eval.py`, `mise run eval-pipeline`, `mise run ci-gate` |
| Golden traces | ✅ | `harness/golden/simple_refactor/` |

---

## Arquitetura do Self-Improvement Loop

```
┌─────────────────────────────────────────────────────────────────────────────┐
                            SELF-IMPROVEMENT LOOP
└─────────────────────────────────────────────────────────────────────────────┘

  1. COLLECT     → hkit run produz trace.otlp.json + verdict.json + resource_profile.json
  2. EVALUATE    → harness/eval.py computa métricas vs golden traces (eval_report.json)
  3. DIAGNOSE    → Identifica padrões de falha (deny_rate, latency, tokens, cost, success_rate)
  4. PROPOSE     → LLM (Nemotron 3 Ultra Free) gera candidate prompts/configs
  5. A/B TEST    → Roda candidate vs baseline em sample tasks (hkit run)
  6. PROMOTE     → Se success_rate +5% AND tokens -10% AND deny_rate -20% → promove
  7. LOG         → Registra promoção em .storage/harness/improvements/<improvement_id>.json
  8. REPEAT      → Loop contínuo com backoff exponencial
```

---

## Critérios de Promoção (Configuráveis via harness.yaml)

```yaml
self_improvement:
  promotion_criteria:
    min_success_rate_improvement_pct: 5.0      # +5% success rate
    max_tokens_regression_pct: -10.0           # -10% tokens (menos é melhor)
    max_deny_rate_regression_pct: -20.0        # -20% deny rate (menos é melhor)
    min_latency_improvement_pct: 0.0           # 0% (não piorar latência)
    min_cost_improvement_pct: 0.0              # 0% (não aumentar custo)
  
  ab_test:
    sample_tasks: 5                            # tasks por candidate
    max_parallel_runs: 3                       # runs simultâneos
    timeout_per_run_sec: 300                   # 5 min por run
  
  loop:
    interval_min: 60                           # intervalo entre ciclos
    backoff_multiplier: 2.0                    # backoff exponencial em falhas
    max_backoff_min: 240                       # max 4 horas
    max_candidates_per_cycle: 3                # candidates a testar por ciclo
  
  model:
    provider: "openrouter"
    model: "nvidia/nemotron-3-ultra-550b-a55b:free"
    temperature: 0.3
    max_tokens: 8192
```

---

## Componentes a Implementar

### 1. `harness/self_improve.py` - Entry Point Principal

```python
#!/usr/bin/env python3
"""Self-Improvement Loop: eval → diagnose → propose → A/B test → promote."""

import argparse
import json
import subprocess
import sys
from pathlib import Path
from typing import Any
from dataclasses import dataclass, asdict
from datetime import datetime, timezone

# Imports do pipeline existente
from harness.eval import EvalPipeline, RunMetrics
```

**Responsabilidades:**
- Orquestrar o loop completo
- Ler `eval_report.json` mais recente
- Chamar `diagnose_failure_patterns()`
- Chamar `propose_candidates()` via Nemotron 3 Ultra
- Orquestrar A/B tests via `hkit run`
- Aplicar critérios de promoção
- Log de promoções

### 2. `harness/diagnose.py` - Análise de Padrões de Falha

```python
def diagnose_failure_patterns(eval_report: dict, top_n: int = 5) -> list[FailurePattern]:
    """Identifica top-N padrões de falha no eval_report."""
    # Analisa:
    # - deny_rate alto → hooks muito restritivos / prompt confuso
    # - tokens alto → prompt verboso / few-shot excessivo  
    # - latency alto → modelo lento / prompt complexo
    # - tool_call_success_rate baixo → tools mal definidas / args errados
    # - cost alto → modelo caro / tokens excessivos
    # - single_slot_violations → resource profile
```

**Output:** Lista de `FailurePattern` com `pattern_type`, `severity`, `affected_runs`, `suggested_focus`

### 3. `harness/propose.py` - Geração de Candidates via LLM

```python
def propose_candidates(
    failure_patterns: list[FailurePattern],
    current_config: dict,
    golden_traces: list[dict],
    model_client: LLMClient
) -> list[Candidate]:
    """Chama Nemotron 3 Ultra para gerar candidate prompts/configs."""
    
    prompt = f"""
    Analise os padrões de falha e proponha melhorias:
    
    Falhas detectadas:
    {failure_patterns}
    
    Config atual:
    {current_config}
    
    Golden traces (baseline de sucesso):
    {golden_traces}
    
    Gere até 3 candidates JSON com:
    - id: unique identifier
    - type: "prompt" | "config" | "strategy"
    - description: o que muda
    - changes: {{...}}  # diff aplicável
    - expected_improvement: {{metric: expected_delta_pct}}
    """
```

### 4. `harness/ab_test.py` - Orquestração A/B Test

```python
def run_ab_test(
    candidate: Candidate,
    baseline_spec: str,
    sample_tasks: list[str],
    runs_dir: Path,
    max_parallel: int = 3
) -> ABTestResult:
    """Roda candidate vs baseline nas sample tasks."""
    # Para cada task:
    #   hkit run start --spec "task" --agent opencode --model <candidate_model> --worktree <wt>
    #   ... agent executa ...
    #   hkit run end --run-id <id>
    # Coleta métricas via eval pipeline
    # Compara candidate vs baseline
```

### 5. `harness/promote.py` - Critérios de Promoção e Log

```python
def evaluate_promotion(
    baseline_metrics: RunMetrics,
    candidate_metrics: RunMetrics,
    criteria: PromotionCriteria
) -> PromotionDecision:
    """Aplica critérios configuráveis e decide promoção."""
    
    success_rate_delta = candidate.success_rate - baseline.success_rate
    tokens_delta_pct = (candidate.tokens_total - baseline.tokens_total) / baseline.tokens_total * 100
    deny_rate_delta = candidate.deny_rate - baseline.deny_rate
    # ... outras métricas
    
    promoted = (
        success_rate_delta >= criteria.min_success_rate_improvement_pct / 100
        and tokens_delta_pct <= criteria.max_tokens_regression_pct
        and deny_rate_delta <= criteria.max_deny_rate_regression_pct / 100
        # ...
    )
    
    return PromotionDecision(promoted, reason, metrics_comparison)
```

---

## Integração com Makefile

```makefile
# harness/harness.mk
.PHONY: self-improve self-improve-once self-improve-daemon

SELF_IMPROVE_DIR ?= .storage/harness/improvements
SELF_IMPROVE_MODEL ?= openrouter/nvidia/nemotron-3-ultra-550b-a55b:free

self-improve-once: sync
	@mkdir -p $(SELF_IMPROVE_DIR)
	@$(VENV_PY) harness/self_improve.py --once \
		--model $(SELF_IMPROVE_MODEL) \
		--output-dir $(SELF_IMPROVE_DIR)

self-improve-daemon: sync
	@mkdir -p $(SELF_IMPROVE_DIR)
	@$(VENV_PY) harness/self_improve.py --daemon \
		--model $(SELF_IMPROVE_MODEL) \
		--output-dir $(SELF_IMPROVE_DIR) \
		--interval-min 60
```

---

## Estrutura de Dados

### FailurePattern
```python
@dataclass
class FailurePattern:
    pattern_type: str  # "high_deny_rate" | "high_tokens" | "high_latency" | "low_tool_success" | "high_cost" | "slot_violation"
    severity: float    # 0.0 - 1.0
    affected_run_ids: list[str]
    suggested_focus: str  # prompt area to improve
    metric_values: dict[str, float]  # actual values
```

### Candidate
```python
@dataclass
class Candidate:
    id: str                    # e.g., "cand_20241122_001"
    type: str                  # "prompt" | "config" | "strategy"
    description: str
    changes: dict[str, Any]    # diff to apply
    expected_improvement: dict[str, float]  # metric -> expected delta %
    created_at: str
    model_used: str
```

### ABTestResult
```python
@dataclass
class ABTestResult:
    candidate_id: str
    baseline_metrics: RunMetrics
    candidate_metrics: RunMetrics
    tasks_tested: list[str]
    promotion_decision: PromotionDecision
    completed_at: str
```

### PromotionDecision
```python
@dataclass
class PromotionDecision:
    promoted: bool
    reason: str
    metrics_comparison: dict[str, Any]
    applied_changes: dict[str, Any] | None
```

### ImprovementLogEntry
```python
@dataclass
class ImprovementLogEntry:
    improvement_id: str        # e.g., "imp_20241122_001"
    candidate_id: str
    promoted: bool
    baseline_run_ids: list[str]
    candidate_run_ids: list[str]
    metrics_before: dict[str, float]
    metrics_after: dict[str, float]
    applied_changes: dict[str, Any] | None
    timestamp: str
```

---

## Fluxo de Execução no Pi

```
┌─────────────────────────────────────────────────────────────────┐
│                    Pi (Nemotron 3 Ultra Free)                   │
│  ┌─────────────────────────────────────────────────────────┐   │
│  │  opencode → Nemotron 3 Ultra (Free)                     │   │
│  │  - Lê eval_report.json + golden traces                  │   │
│  │  - Diagnostica failure patterns                         │   │
│  │  - Gera candidate prompts/configs                       │   │
│  │  - Retorna candidates JSON                              │   │
│  └─────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────┘
                              │
                              ▼
┌─────────────────────────────────────────────────────────────────┐
│              Orca Orchestration (Local Machine)                 │
│  ┌─────────────────────────────────────────────────────────┐   │
│  │  harness/self_improve.py (orquestrador)                 │   │
│  │  - Chama propose via opencode API                       │   │
│  │  - Lança hkit run para A/B tests                        │   │
│  │  - Roda eval pipeline nos results                       │   │
│  │  - Aplica promotion criteria                            │   │
│  │  - Log em .storage/harness/improvements/                │   │
│  └─────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────┘
```

---

## Comando para Lançar Worker no Pi

```bash
# No Pi (já configurado com provider centai gratuito)
cd /Users/shibuka/orca/agent-harness

# 1. Garante que o modelo free está disponível
opencode models | grep nemotron

# 2. Lança worker de self-improvement (via Orca orchestration)
orca orchestration worker-start \
  --spec "$(cat specs/self-improvement.md)" \
  --worktree harness-self-improve \
  --agent opencode \
  --model openrouter/nvidia/nemotron-3-ultra-550b-a55b:free \
  --env TRACEPARENT="..." --env TRACESTATE="..."

# 3. O worker vai:
#    - Ler eval_report.json recente (.storage/harness/eval_report.json)
#    - Identificar top-N failure patterns
#    - Gerar candidate prompts via Nemotron 3 Ultra
#    - Criar spec para A/B test
#    - Lançar hkit run para candidate vs baseline
#    - Comparar métricas e promover se critérios atendidos
```

---

## Próximos Passos de Implementação

1. **Criar `harness/self_improve.py`** - Orquestrador principal
2. **Criar `harness/diagnose.py`** - Análise de failure patterns
3. **Criar `harness/propose.py`** - Geração de candidates via LLM
4. **Criar `harness/ab_test.py`** - Orquestração A/B test
5. **Criar `harness/promote.py`** - Critérios de promoção + log
6. **Adicionar config em `harness.yaml`** - `self_improvement` section
7. **Adicionar targets no `harness.mk`** - `self-improve-once`, `self-improve-daemon`
8. **Testar loop completo** com `simple_refactor` golden trace
9. **Validar promoção** em task real

---

## Testes

- [ ] `python3 harness/self_improve.py --once` roda um ciclo completo
- [ ] Failure patterns detectados corretamente em eval_report com falhas conhecidas
- [ ] Candidates gerados têm formato JSON válido
- [ ] A/B test executa hkit run start/end corretamente
- [ ] Promotion criteria aplicados corretamente
- [ ] Log de melhorias escrito em `.storage/harness/improvements/`
- [ ] `make self-improve-once` passa
- [ ] Loop daemon roda sem vazamento de recursos

---

## Referências

- WS7 Eval Pipeline: `specs/ws7-eval.md`
- hkit run: `crates/hkit-cli/src/run.rs`
- Golden traces: `harness/golden/simple_refactor/`
- Nemotron 3 Ultra Free: `openrouter/nvidia/nemotron-3-ultra-550b-a55b:free`
- Video referência: https://youtu.be/UUg5oij7ptw?is=EziBcC1t1XdUmTWM