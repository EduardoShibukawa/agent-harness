---
type: Reference
id: REF-WORKSHOP-METRICS
title: "Workshop metrics — referência"
description: "Funções públicas, uso e notas de implementação do slice `metrics`."
rag_index: false
tags: [reference, workshop, metrics]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `metrics` — referência

Dicionário de métricas versionado e rollup determinístico de eventos e spans.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## Uso e implementação

```bash
mix workshop.metrics --json --db .storage/orchestrator/state.db --trace-dir .storage/orchestrator/traces
```

```elixir
Workshop.Metrics.Projection.compute(events, spans)
```

Implementação:

- `Dictionary` guarda os nomes de métricas versionados (inclui cobertura de eval por agente
  especializado, SPEC-H64 AC-8). Rollup só usa chaves do dicionário.
- `Projection.compute/2` é determinístico sobre a lista de eventos e spans: calcula taxas,
  contagens e p50/p95 sem precisar de banco ou relógio.

## `Workshop.Metrics.Dictionary`

Fonte: [`../../../projects/orchestrator/lib/workshop/metrics/dictionary.ex`](../../../projects/orchestrator/lib/workshop/metrics/dictionary.ex).

Authoritative metric dictionary per SPEC-H63 §4.

### Funções públicas

#### `Workshop.Metrics.Dictionary.all/0`

```elixir
def all
```

Implementação: [`dictionary.ex:15`](../../../projects/orchestrator/lib/workshop/metrics/dictionary.ex#L15).

```elixir
@spec all() :: [metric()]
```

#### `Workshop.Metrics.Dictionary.get/1`

```elixir
def get(name)
```

Implementação: [`dictionary.ex:325`](../../../projects/orchestrator/lib/workshop/metrics/dictionary.ex#L325).

```elixir
@spec get(String.t()) :: metric() | nil
```

#### `Workshop.Metrics.Dictionary.coverage_rule/1`

```elixir
def coverage_rule(name)
```

Implementação: [`dictionary.ex:327`](../../../projects/orchestrator/lib/workshop/metrics/dictionary.ex#L327).

```elixir
@spec coverage_rule(String.t()) :: float()
```

#### `Workshop.Metrics.Dictionary.definition_version/1`

```elixir
def definition_version(name)
```

Implementação: [`dictionary.ex:329`](../../../projects/orchestrator/lib/workshop/metrics/dictionary.ex#L329).

```elixir
@spec definition_version(String.t()) :: String.t()
```

## `Workshop.Metrics.Projection`

Fonte: [`../../../projects/orchestrator/lib/workshop/metrics/projection.ex`](../../../projects/orchestrator/lib/workshop/metrics/projection.ex).

Pure deterministic metric projection from events and spans.

### Funções públicas

#### `Workshop.Metrics.Projection.compute/3`

```elixir
def compute(events, spans, opts \\ [])
```

Implementação: [`projection.ex:17`](../../../projects/orchestrator/lib/workshop/metrics/projection.ex#L17).

```elixir
@spec compute([event()], [span()], keyword()) :: [metric_record()]
```

#### `Workshop.Metrics.Projection.default_window/1`

```elixir
def default_window(e)
```

Implementação: [`projection.ex:309`](../../../projects/orchestrator/lib/workshop/metrics/projection.ex#L309).

