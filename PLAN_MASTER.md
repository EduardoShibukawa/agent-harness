# Plano Mestre: Agent-Harness Observability + Eval Pipeline
**Otimizado para execução paralela com Qwen 3.8 Flash Free (Cent AI) via Orca Orchestration**

> **Status (2026-11): executado.** Este documento é o plano original, mantido como
> registro histórico. O estado real de cada workstream está anotado em
> `specs/ws1..ws7` (seções "Status"). Resumo: WS1, WS2, WS5, WS6, WS7 implementados
> e verificados; WS3b (Pi) implementado com abordagem diferente (sem SDK OTel);
> WS3a (opencode) e WS3c (dsh) implementados (2026-11, ver specs); WS4 implementado,
> registro no Orca pendente de decisão (sem CLI para registrar catalogs). Verificação local: `mise run test-all` + `mise run ci-gate`.
> Repo canônico: `/Users/shibuka/orca/workspaces/agent-harness/squid` (os paths
> `/Users/shibuka/orca/agent-harness` abaixo são históricos).
> **Composição CLI (2026-11):** os comandos de lab Dream
> (`bootstrap`/`orchestrate`/`mine`/`eval`/`dream-loop`) não são Rust nativo —
> roteiam via `hkit dream <cmd>` para o plugin Python `hkit-dream` em `data-ml/`
> (contrato versionado; `hkit doctor` reporta presença/origem/versão).

---

## 🎯 Objetivo Final

Pipeline completo: **Task → Trace OTel → Eval → Verdict**  
Com **single-slot GPU local** respeitado, **cloud paralelo** via Cent AI, **OTel unificado** em todos agents.

---

## 📦 Workstreams Paralelos (Independentes → Podem Rodar Simultâneos)

| WS | Nome | Duração estimada | Dependências | Executor |
|----|------|------------------|--------------|----------|
| **WS1** | **OTel Core & Collector** | 2-3h | — | Qwen (Cent AI) |
| **WS2** | **hkit CLI: `run start/end` + Trace Correlation** | 2-3h | WS1 | Qwen (Cent AI) |
| **WS3** | **Adapters OTel: opencode, Pi, dsh** | 3-4h | WS1 | Qwen (Cent AI) ×3 paralelo |
| **WS4** | **Agent Catalogs: Cent AI, dsh, DeepSeek** | 1-2h | — | Qwen (Cent AI) |
| **WS5** | **ptop Integration + Resource Profiles** | 1-2h | WS1 | Qwen (Cent AI) |
| **WS6** | **hkit Route: Providers Cloud (Cent AI, DeepSeek)** | 1-2h | WS1, WS4 | Qwen (Cent AI) |
| **WS7** | **Eval Pipeline: Trace → Metrics → Verdict** | 2-3h | WS1, WS2 | Qwen (Cent AI) |

---

## 🔗 Dependências Críticas

```
WS1 (OTel Core) ──────────────────────┬──→ WS2 (hkit run)
         │                             ├──→ WS3 (Adapters) 
         │                             ├──→ WS5 (ptop)
         │                             └──→ WS6 (Route)
         │
         └──→ WS4 (Catalogs) ──────────┘
                              │
         WS2 + WS3 + WS5 + WS6 ──→ WS7 (Eval Pipeline)
```

---

## 🚀 Como Lançar em Paralelo (Orca Orchestration)

```bash
# 1. Prepara trace root
export TRACEPARENT="00-$(openssl rand -hex 16)-0000000000000000-01"
export TRACESTATE="orca.worktree=harness-otel,orca.run_id=plan-$(date +%s)"

# 2. Lança TODOS os workstreams independentes EM PARALELO (Wave 1)
orca orchestration worker-start \
  --spec "$(cat specs/ws1-otel-core.md)" \
  --worktree harness-otel-core \
  --agent qwen38-flash-free \
  --env TRACEPARENT="$TRACEPARENT" --env TRACESTATE="$TRACESTATE" &

orca orchestration worker-start \
  --spec "$(cat specs/ws4-catalogs.md)" \
  --worktree harness-catalogs \
  --agent qwen38-flash-free \
  --env TRACEPARENT="$TRACEPARENT" --env TRACESTATE="$TRACESTATE" &

# 3. Aguarda WS1 + WS4 concluírem
wait

# 4. Lança wave 2 (dependem de WS1)
orca orchestration worker-start \
  --spec "$(cat specs/ws2-hkit-run.md)" \
  --worktree harness-hkit-run \
  --agent qwen38-flash-free \
  --env TRACEPARENT="$TRACEPARENT" --env TRACESTATE="$TRACESTATE" &

orca orchestration worker-start \
  --spec "$(cat specs/ws3-adapters-opencode.md)" \
  --worktree harness-adapter-opencode \
  --agent qwen38-flash-free \
  --env TRACEPARENT="$TRACEPARENT" --env TRACESTATE="$TRACESTATE" &

orca orchestration worker-start \
  --spec "$(cat specs/ws3-adapters-pi.md)" \
  --worktree harness-adapter-pi \
  --agent qwen38-flash-free \
  --env TRACEPARENT="$TRACEPARENT" --env TRACESTATE="$TRACESTATE" &

orca orchestration worker-start \
  --spec "$(cat specs/ws3-adapters-dsh.md)" \
  --worktree harness-adapter-dsh \
  --agent qwen38-flash-free \
  --env TRACEPARENT="$TRACEPARENT" --env TRACESTATE="$TRACESTATE" &

orca orchestration worker-start \
  --spec "$(cat specs/ws5-ptop.md)" \
  --worktree harness-ptop \
  --agent qwen38-flash-free \
  --env TRACEPARENT="$TRACEPARENT" --env TRACESTATE="$TRACESTATE" &

orca orchestration worker-start \
  --spec "$(cat specs/ws6-route.md)" \
  --worktree harness-route \
  --agent qwen38-flash-free \
  --env TRACEPARENT="$TRACEPARENT" --env TRACESTATE="$TRACESTATE" &

# 5. Aguarda wave 2
wait

# 6. Lança wave 3 (eval)
orca orchestration worker-start \
  --spec "$(cat specs/ws7-eval.md)" \
  --worktree harness-eval \
  --agent qwen38-flash-free \
  --env TRACEPARENT="$TRACEPARENT" --env TRACESTATE="$TRACESTATE" &
```

---

## 📋 Specs por Workstream (Prontas para `worker-start --spec`)

### WS1: OTel Core & Collector
```markdown
# WS1: OTel Core & Collector

## Objetivo
- hkit-core/hkit-cli: adicionar `opentelemetry` + `opentelemetry-otlp` (Rust)
- CLI `hkit run start/end` que cria trace root, injeta TRACEPARENT/TRACESTATE
- Collector sidecar config (`.storage/harness/otelcol/config.yaml`)
- FileExporter OTLP JSON para `.storage/harness/runs/<run_id>/trace.otlp.json`

## Entregáveis
- [ ] Cargo.toml updates (opentelemetry, opentelemetry-otlp, opentelemetry-sdk)
- [ ] `hkit run start --spec "..." --agent <x> --worktree <y>` → meta.json + traceparent
- [ ] `hkit run end --run-id <id>` → lê trace, correla, gera verdict.json
- [ ] Collector systemd/script para iniciar por worktree
- [ ] Testes: `cargo test` + integração com Jaeger local

## Contexto
- Repo: /Users/shibuka/orca/workspaces/agent-harness/squid (histórico: `~/orca/agent-harness`)
- hkit-core/src/lib.rs, hkit-cli/src/main.rs, hkit-cli/src/hook.rs
- Semantic conventions: gen_ai, code, hkit custom attributes
```

### WS2: hkit Run + Trace Correlation
```markdown
# WS2: hkit Run Commands + Trace Correlation

## Objetivo
- Implementar `hkit run start/end` completo
- Correlação de spans por `run_id` = `trace_id`
- Agregação: hook events, tool calls, LLM calls, verify, resource profile
- Output: `verdict.json` + `resource_profile.json` + `summary.md`

## Entregáveis
- [ ] `hkit run start` cria `.storage/harness/runs/<run_id>/` + meta.json
- [ ] `hkit run end` lê trace.otlp.json, computa métricas, escreve verdict
- [ ] Métricas: success_rate, token_usage, deny_count, latency_p95, gpu_peak_gb
- [ ] Integração com `hkit verify --diff` receipt
- [ ] CLI flags: `--agent`, `--worktree`, `--model`, `--budget-cents`
```

### WS3: Adapters OTel (3 sub-tasks paralelos)
```markdown
# WS3a: opencode Adapter OTel
## Objetivo
- adapters/opencode_plugin.ts: adicionar @opentelemetry/sdk-node
- Instrumentar: tool.execute.before/after, session.idle, LLM calls
- Exportar para collector sidecar (OTLP HTTP localhost:4318)
- Propagar TRACEPARENT/TRACESTATE do env

# WS3b: Pi Adapter OTel  
## Objetivo
- adapters/pi_extension.ts + src/copilot/llm_client.py
- Instrumentar: tool calls, LLM calls (llm_client.py), copilot turns
- Exportar OTLP Python
- Capturar: customer_id, approval_id, turn metadata

# WS3c: dsh Adapter OTel
## Objetivo
- Wrapper para `dsh-tui` que injeta TRACEPARENT via env
- Se dsh-tui suportar --model/env vars → instrumentar LLM calls
- Caso contrário: span `agent.task` com attributes + events de tool calls via hook
```

### WS4: Agent Catalogs
```markdown
# WS4: Agent Catalogs (Cent AI, dsh, DeepSeek)

## Entregáveis
- [ ] agent-session-option-catalog-centai.js (models: qwen3:8b-flash-free, qwen3:14b-free, qwen3:32b-free; listModels via API)
- [ ] agent-session-option-catalog-dsh.js (models via `dsh models` ou DeepSeek API)
- [ ] agent-session-option-catalog-deepseek.js (via omp ou provider nativo)
- [ ] Registro no Orca: adicionar ao agent-launch picker
- [ ] Testes: `orca agent list` mostra novos providers
```

### WS5: ptop Integration
```markdown
# WS5: ptop Resource Profiler Integration

## Objetivo
- Wrapper Python `harness/ptop.py` para `--for --export` + parsing JSON
- Integrar no `hkit run start/end`: lança `ptop --for 30s --pid <ollama_pid>` em background
- Anexa `resource_profile.json` ao trace OTel
- Validação single-slot: RSS < 26GB, detecta 2+ modelos locais

## Entregáveis
- [ ] harness/ptop.py com `capture(pid, duration, probes)` → dict
- [ ] hkit run start lança ptop background, run end coleta resultado
- [ ] Métricas: cpu.utilization, memory.rss_gb, gpu.vram_gb, heap allocations
- [ ] Check `check_single_slot()` → FAIL se >1 modelo local ou RSS > 26GB
```

### WS6: hkit Route Providers Cloud
```markdown
# WS6: hkit Route - Providers Cloud (Cent AI, DeepSeek)

## Objetivo
- Adicionar Cent AI e DeepSeek como providers no `hkit route`
- Pool assignment: BulkCoder / FastScout / FrontierReasoner
- Quota awareness: `free_only` flag, quota threshold
- Fallback chain: Cent AI free → DeepSeek free → Local (Ornith/Qwen)

## Entregáveis
- [ ] crates/hkit-cli/src/route.rs: discovered providers Cent AI, DeepSeek
- [ ] crates/hkit-core/src/route.rs: quota check, cost_tier=free
- [ ] Laya escalation considera cloud free antes de local
- [ ] Testes: `hkit route --pool bulk-coder --free_only` retorna qwen3:8b-flash-free
```

### WS7: Eval Pipeline
```markdown
# WS7: Eval Pipeline - Trace → Metrics → Verdict

## Objetivo
- Script `harness/eval.py` lê `.storage/harness/runs/*/trace.otlp.json`
- Computa métricas padrão + custom (deny_rate, token_efficiency, tool_call_success)
- Compara contra baselines (golden traces)
- Output: `eval_report.json` + `eval_report.md` + CI gate

## Entregáveis
- [ ] harness/eval.py com DuckDB/SQLite para query traces
- [ ] Métricas: success_rate, avg_latency_ms, tokens_per_task, deny_rate, cost_cents
- [ ] Golden traces em `harness/golden/` para regressão
- [x] `mise run eval-pipeline` roda pipeline completo (não `make test-evals`, que é o gate do produto)
- [ ] CI gate: `eval_report.json` → PASS/FAIL threshold
```

---

## ⚡ Execução Otimizada: 3 Waves

| Wave | Workstreams | Paralelismo | Tempo Total |
|------|-------------|-------------|-------------|
| **1** | WS1, WS4 | 2 workers | ~3h |
| **2** | WS2, WS3a, WS3b, WS3c, WS5, WS6 | 6 workers | ~4h |
| **3** | WS7 | 1 worker | ~3h |

**Total estimado: ~10h wall-clock** (vs ~25h sequencial)

---

## 🔧 Pré-requisitos (Fazer Antes - 30 min)

```bash
# 1. Verifica Cent AI quota
curl -s -H "Authorization: Bearer $CENTAI_API_KEY" https://api.cent.ai/v1/quota | jq '.free_remaining'

# 2. Instala ptop (já feito)
# 3. Prepara worktrees
for ws in otel-core catalogs hkit-run adapter-opencode adapter-pi adapter-dsh ptop route eval; do
  orca worktree create --name harness-$ws --parent-worktree active --agent qwen38-flash-free
done

# 4. Collector sidecar (opcional): template versionado em harness/otelcol/config.yaml,
#    renderizado por scripts/start_otelcol.ts (TypeScript; node --experimental-strip-types).
#    hkit NÃO depende do collector — ele escreve trace.otlp.json diretamente.
node --experimental-strip-types scripts/start_otelcol.ts <worktree> <run_id>           # inicia
node --experimental-strip-types scripts/start_otelcol.ts <worktree> <run_id> --dry-run # só renderiza
```

---

## ✅ Critérios de Aceite Final

| Critério | Como Verificar |
|----------|----------------|
| **Single-slot GPU respeitado** | `ptop` reporta <26GB RSS, 0 modelo local paralelo |
| **OTel unificado** | Trace único no Jaeger com spans de: opencode, Pi, dsh, hkit, ptop |
| **Cloud paralelo** | 6+ workers Qwen flash free rodando simultâneos no Orca |
| **Eval automatizado** | `mise run ci-gate` → `ci_gate.status == PASS` |
| **Verdict por run** | `hkit run end` gera `verdict.json` com métricas completas |

---

## 🎬 Estado Atual e Como Verificar

O plano já foi executado (ver banner no topo). Para validar do zero:

```bash
mise install                 # python 3.13, uv, node 26, bun 1.4.4
mise run test-all            # cargo test + pytest (skips documentados) + data-ml + catálogos
mise run eval-pipeline       # gera .storage/harness/eval_report.{json,md}
mise run ci-gate             # exit 0 iff ci_gate.status == PASS
hkit run start --spec "smoke" --agent centai --worktree smoke --model hy4-flash-free --output /tmp/run1
hkit run end --run-id run1 --runs-root /tmp
```

Pendências conhecidas: registro dos catálogos no Orca (sem mecanismo oficial; ver
specs/ws4-catalogs.md); `otelcol-contrib`/Jaeger não
instalados; suíte Python do produto tem skips documentados (pacote `altpay`/`etl`
não vendorizado neste repo — ver `tests/conftest.py`).
