---
type: Reference
id: REF-WORKSHOP-MERGE
title: "Workshop merge — referência"
description: "Funções públicas, uso e notas de implementação do slice `merge`."
rag_index: false
tags: [reference, workshop, merge]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `merge` — referência

Avaliação de resultado de merge e registro de falhas pós-merge.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## `Workshop.Merge.Failure`

Fonte: [`../../../projects/orchestrator/lib/workshop/merge/failure.ex`](../../../projects/orchestrator/lib/workshop/merge/failure.ex).

Post-merge failure policy, root cause and learning proposal (SPEC-H64 AC-5).

### Funções públicas

#### `Workshop.Merge.Failure.policy/2`

```elixir
def policy(severity, opts \\ [])
```

Implementação: [`failure.ex:7`](../../../projects/orchestrator/lib/workshop/merge/failure.ex#L7).

```elixir
@spec policy(atom(), keyword() | map()) :: :revert_first | :fix_forward
```

#### `Workshop.Merge.Failure.root_cause/1`

```elixir
def root_cause(:test_failure)
```

Implementação: [`failure.ex:16`](../../../projects/orchestrator/lib/workshop/merge/failure.ex#L16).

```elixir
@spec root_cause(atom()) :: String.t()
```

#### `Workshop.Merge.Failure.proposal/1`

```elixir
def proposal(params) when is_map(params)
```

Implementação: [`failure.ex:24`](../../../projects/orchestrator/lib/workshop/merge/failure.ex#L24).

```elixir
@spec proposal(map()) :: {:ok, map()} | {:error, term()}
```

#### `Workshop.Merge.Failure.context_entry/1`

```elixir
def context_entry(proposal)
```

Implementação: [`failure.ex:56`](../../../projects/orchestrator/lib/workshop/merge/failure.ex#L56).

```elixir
@spec context_entry(map()) :: map()
```

## `Workshop.Merge.Outcome`

Fonte: [`../../../projects/orchestrator/lib/workshop/merge/outcome.ex`](../../../projects/orchestrator/lib/workshop/merge/outcome.ex).

Merge outcome record and 14-day observation window (SPEC-H64 AC-4).

### Funções públicas

#### `Workshop.Merge.Outcome.observation_window_days/0`

```elixir
def observation_window_days
```

Implementação: [`outcome.ex:13`](../../../projects/orchestrator/lib/workshop/merge/outcome.ex#L13).

```elixir
@spec observation_window_days() :: pos_integer()
```

#### `Workshop.Merge.Outcome.new/1`

```elixir
def new(params) when is_map(params)
```

Implementação: [`outcome.ex:18`](../../../projects/orchestrator/lib/workshop/merge/outcome.ex#L18).

```elixir
@spec new(map()) :: {:ok, outcome()} | {:error, {:missing_fields, [atom()]} | {:invalid, atom()} | :invalid}
```

#### `Workshop.Merge.Outcome.record/3`

```elixir
def record(outcome, meta \\ %{}, event_log \\ EventLog)
```

Implementação: [`outcome.ex:49`](../../../projects/orchestrator/lib/workshop/merge/outcome.ex#L49).

```elixir
@spec record(outcome(), map(), atom() | pid()) :: {:ok, map()} | {:error, term()}
```

