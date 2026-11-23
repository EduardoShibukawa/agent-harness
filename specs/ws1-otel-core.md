# WS1: OTel Core & Collector

> **Status (verified 2026-11): implemented, with deviations.** No `opentelemetry-otlp`
> crate: `hkit-core` emits OTLP/JSONL directly via a custom `SpanExporter`
> (`crates/hkit-core/src/otel.rs`); no network client is needed. The collector
> config is a versioned template at `harness/otelcol/config.yaml`, rendered by
> `scripts/start_otelcol.ts` (TypeScript, repo standard — not `.sh`). Collector
> and Jaeger are optional sidecars; `hkit run` does not depend on them.
> `tracestate` keys are compact (`orcarun`, `orcawt`, `orcaagent`) because
> tracestate keys do not allow dots.

## Objetivo
- hkit-core/hkit-cli: adicionar `opentelemetry` + `opentelemetry-otlp` (Rust)
- CLI `hkit run start/end` que cria trace root, injeta TRACEPARENT/TRACESTATE
- Collector sidecar config (`.storage/harness/otelcol/config.yaml`)
- FileExporter OTLP JSON para `.storage/harness/runs/<run_id>/trace.otlp.json`

## Entregáveis
- [x] Cargo.toml updates (`opentelemetry` + `opentelemetry_sdk`; **sem** `opentelemetry-otlp` — ver nota acima)
- [x] `hkit run start --spec "..." --agent <x> --worktree <y>` → meta.json + traceparent (verificado por smoke test)
- [x] `hkit run end --run-id <id>` → lê trace, correla, gera verdict.json (fail-closed sem receipt)
- [x] Collector por worktree: `scripts/start_otelcol.ts` + template versionado `harness/otelcol/config.yaml` (dry-run e boot verificados; template corrigido: `send_batch_size` obrigatório e telemetria do collector movida para a porta 8889 para não colidir com o Jaeger)
- [x] Testes: `cargo test` (122 pass). Integração com Jaeger **verificada** (2026-11): `otelcol-contrib` v0.165.0 + Jaeger v2.23.0 (binários em `~/.local/bin/`, instalados a partir dos releases oficiais; não são dependências do repo). Fluxo completo verificado: plugin opencode → OTLP/HTTP :4318 → collector → Jaeger (`:4317`) → span `agent.task`/`tool.call` visível na API do Jaeger (`/api/traces/<traceId>`), parented ao span-raiz do hkit via TRACEPARENT. Jaeger fica atrás de flag no template (bloco `otlp/jaeger` comentado por padrão)

## Contexto
- Repo: /Users/shibuka/orca/workspaces/agent-harness/squid
- hkit-core/src/lib.rs, hkit-cli/src/main.rs, hkit-cli/src/hook.rs
- Semantic conventions: gen_ai, code, hkit custom attributes

## Arquivos a modificar/criar
- crates/hkit-core/Cargo.toml
- crates/hkit-cli/Cargo.toml
- crates/hkit-core/src/otel.rs (novo - OTel SDK init, span creation)
- crates/hkit-cli/src/run.rs (novo - run start/end commands)
- crates/hkit-cli/src/main.rs (adicionar subcommand run)
- harness/otelcol/config.yaml (template versionado; renderizado para .storage/harness/otelcol/)
- scripts/start_otelcol.ts (TS; renderiza o template e inicia o collector por worktree)

## Semantic Conventions (atributos obrigatórios)
```rust
// Span: agent.task (root)
attributes: {
  "orca.run_id": "<uuid>",
  "orca.worktree": "<name>",
  "orca.agent": "<type>",
  "orca.dispatch_id": "<uuid>",
  "gen_ai.system": "centai|ollama|anthropic|openai|deepseek",
  "gen_ai.request.model": "<model_id>",
  "hkit.version": "0.1.0"
}

// Span: tool.call
attributes: {
  "code.function": "<tool_name>",
  "code.namespace": "agent.tools",
  "hkit.phase": "pre|post|stop"
}
events: [
  {"name": "hook.pre", "attributes": {"hkit.rule_id": "...", "hkit.decision": "allow|deny"}},
  {"name": "hook.post", "attributes": {"hkit.circuit_breaker": "..."}}
]

// Span: llm.call
attributes: {
  "gen_ai.system": "...",
  "gen_ai.request.model": "...",
  "gen_ai.operation.name": "chat",
  "gen_ai.usage.input_tokens": N,
  "gen_ai.usage.output_tokens": N,
  "gen_ai.response.finish_reason": "stop|length|tool_calls"
}
events: [
  {"name": "gen_ai.prompt", "attributes": {"content": "..."}},
  {"name": "gen_ai.completion", "attributes": {"content": "..."}}
]

// Span: hkit.verify
attributes: {
  "hkit.verdict": "PASS|FAIL",
  "hkit.tests_run": N,
  "hkit.tests_passed": N,
  "hkit.tests_failed": N,
  "hkit.receipt_hash": "..."
}

// Span: resource.profile (ptop)
attributes: {
  "cpu.utilization_percent": N,
  "memory.rss_gb": N,
  "gpu.vram_gb": N,
  "heap.allocations_per_sec": N
}
```

## CLI Interface
```bash
# Inicia run
hkit run start \
  --spec "Task description" \
  --agent opencode|pi|dsh|centai|ornith|qwen \
  --worktree alti-mvp1 \
  --model qwen3:8b-flash-free \
  --budget-cents 5000 \
  --output .storage/harness/runs/run_abc123/

# Finaliza run
hkit run end --run-id run_abc123
# → lê trace.otlp.json, computa métricas, escreve verdict.json + resource_profile.json
```

## Critérios de Aceite
- [ ] `cargo test` passa (incluindo novos testes OTel)
- [ ] `hkit run start` cria trace root com TRACEPARENT/TRACESTATE no env
- [ ] Collector recebe spans de hkit, adapters, ptop
- [ ] `hkit run end` gera verdict.json com métricas completas
- [ ] Trace visualizável no Jaeger local (docker run jaegertracing/all-in-one)