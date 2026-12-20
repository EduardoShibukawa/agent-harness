---
type: Reference
id: REF-WORKSHOP-AGENT
title: "Workshop agent — referência"
description: "Funções públicas, uso e notas de implementação do slice `agent`."
rag_index: false
tags: [reference, workshop, agent]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `agent` — referência

Adapter para agentes externos (pi/codex) e catálogo de ferramentas do agente embutido.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## `Workshop.Agent.External`

Fonte: [`../../../projects/orchestrator/lib/workshop/agent/external.ex`](../../../projects/orchestrator/lib/workshop/agent/external.ex).

Adapter for external agents (pi/codex) with the same interface as `Workshop.Agent`.

  Runs an external command in the worktree with a timeout, captures stdout/stderr
  and exit code, writes a run record, and returns the same result shape as
  `Workshop.Agent.run/2`. This keeps external agents compatible with the ADLC
  loop (SPEC-H68 AC-5).

### Funções públicas

#### `Workshop.Agent.External.run/2`

```elixir
def run(workdir, opts \\ [])
```

Implementação: [`external.ex:14`](../../../projects/orchestrator/lib/workshop/agent/external.ex#L14).

```elixir
@spec run(String.t(), keyword()) :: {:ok, map()} | {:error, term()}
```

## `Workshop.Agent.Tools`

Fonte: [`../../../projects/orchestrator/lib/workshop/agent/tools.ex`](../../../projects/orchestrator/lib/workshop/agent/tools.ex).

Tool definitions and execution for `Workshop.Agent`.

  Tools are described as OpenAI function-calling schemas. Built-in tools are
  listed here; extensions can append more via the `:tool_defs` hook. Execution
  is dispatched by name, so new tools only need to be added to `execute/3`.

### Funções públicas

#### `Workshop.Agent.Tools.list/1`

```elixir
def list(ctx)
```

Implementação: [`tools.ex:14`](../../../projects/orchestrator/lib/workshop/agent/tools.ex#L14).

```elixir
@spec list(map()) :: [map()]
```

#### `Workshop.Agent.Tools.execute/3`

```elixir
def execute(name, args, ctx)
```

Implementação: [`tools.ex:43`](../../../projects/orchestrator/lib/workshop/agent/tools.ex#L43).

```elixir
@spec execute(String.t(), map(), map()) :: {:ok, term()} | {:error, term()}
```

