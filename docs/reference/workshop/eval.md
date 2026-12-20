---
type: Reference
id: REF-WORKSHOP-EVAL
title: "Workshop eval — referência"
description: "Funções públicas, uso e notas de implementação do slice `eval`."
rag_index: false
tags: [reference, workshop, eval]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `eval` — referência

Runner de tarefas de eval e recorder append-only de resultados.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## `Workshop.Eval.Recorder`

Fonte: [`../../../projects/orchestrator/lib/workshop/eval/recorder.ex`](../../../projects/orchestrator/lib/workshop/eval/recorder.ex).

### Funções públicas

#### `Workshop.Eval.Recorder.append/1`

```elixir
def append(r)
```

Implementação: [`recorder.ex:8`](../../../projects/orchestrator/lib/workshop/eval/recorder.ex#L8).

#### `Workshop.Eval.Recorder.compute_decision/1`

```elixir
def compute_decision(task)
```

Implementação: [`recorder.ex:19`](../../../projects/orchestrator/lib/workshop/eval/recorder.ex#L19).

#### `Workshop.Eval.Recorder.attach/2`

```elixir
def attach(record, %{trace_id: tid, span_id: sid}) when is_binary(tid) and is_binary(sid)
```

Implementação: [`recorder.ex:69`](../../../projects/orchestrator/lib/workshop/eval/recorder.ex#L69).

```elixir
@spec attach(map(), map()) :: {:ok, map()} | {:error, :invalid_trace_context}
```

#### `Workshop.Eval.Recorder.mine/2`

```elixir
def mine(spans, opts \\ []) when is_list(spans)
```

Implementação: [`recorder.ex:81`](../../../projects/orchestrator/lib/workshop/eval/recorder.ex#L81).

```elixir
@spec mine([map()], keyword()) :: [map()]
```

#### `Workshop.Eval.Recorder.dataset_case/2`

```elixir
def dataset_case(record, spans \\ []) when is_map(record)
```

Implementação: [`recorder.ex:108`](../../../projects/orchestrator/lib/workshop/eval/recorder.ex#L108).

```elixir
@spec dataset_case(map(), [map()]) :: map()
```

#### `Workshop.Eval.Recorder.guardrails/0`

```elixir
def guardrails
```

Implementação: [`recorder.ex:131`](../../../projects/orchestrator/lib/workshop/eval/recorder.ex#L131).

```elixir
@spec guardrails() :: [String.t()]
```

## `Workshop.Eval.Runner`

Fonte: [`../../../projects/orchestrator/lib/workshop/eval/runner.ex`](../../../projects/orchestrator/lib/workshop/eval/runner.ex).

### Funções públicas

#### `Workshop.Eval.Runner.load_task/1`

```elixir
def load_task(n)
```

Implementação: [`runner.ex:4`](../../../projects/orchestrator/lib/workshop/eval/runner.ex#L4).

#### `Workshop.Eval.Runner.run_single_call/3`

```elixir
def run_single_call(t, cmd, _o)
```

Implementação: [`runner.ex:16`](../../../projects/orchestrator/lib/workshop/eval/runner.ex#L16).

#### `Workshop.Eval.Runner.run_code_mode/3`

```elixir
def run_code_mode(t, cmd, _o)
```

Implementação: [`runner.ex:20`](../../../projects/orchestrator/lib/workshop/eval/runner.ex#L20).

