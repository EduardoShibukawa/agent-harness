---
type: Reference
id: REF-WORKSHOP-SETUP
title: "Workshop setup — referência"
description: "Funções públicas, uso e notas de implementação do slice `setup`."
rag_index: false
tags: [reference, workshop, setup]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `setup` — referência

Inspeção do repo e plano de setup com hash e verificação de drift.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## Uso e implementação

```bash
mix workshop.setup --dry-run
mix workshop.setup --apply --confirm <plan_hash>
mix workshop.setup --verify <plan_hash>
```

Implementação:

- `Inspect` lê o repo (workflows, labels, capabilities do plano GitHub) e devolve dados
  estruturados; não escreve.
- `Plan.build/1` monta o plano a partir da inspeção: checks obrigatórios, branch protection,
  rulesets, merge queue, `auto_merge: :disabled`, passos de rollback, workflows propostos,
  labels e CODEOWNERS.
- `Plan.hash/1` gera o hash determinístico do plano. `apply` exige `--confirm` igual ao hash
  atual e não pode ser combinado com `--dry-run`. No MVP o apply só confirma o hash e para;
  o melhor esforço de apply via GitHub API não está implementado.

## `Workshop.Setup.Inspect`

Fonte: [`../../../projects/orchestrator/lib/workshop/setup/inspect.ex`](../../../projects/orchestrator/lib/workshop/setup/inspect.ex).

Repository inspection for workshop setup.

### Funções públicas

#### `Workshop.Setup.Inspect.run/1`

```elixir
def run(worktree)
```

Implementação: [`inspect.ex:20`](../../../projects/orchestrator/lib/workshop/setup/inspect.ex#L20).

```elixir
@spec run(String.t()) :: {:ok, inspection()} | {:error, String.t()}
```

## `Workshop.Setup.Plan`

Fonte: [`../../../projects/orchestrator/lib/workshop/setup/plan.ex`](../../../projects/orchestrator/lib/workshop/setup/plan.ex).

Builds a dry-run setup plan from inspection data.

### Funções públicas

#### `Workshop.Setup.Plan.build/1`

```elixir
def build(i)
```

Implementação: [`plan.ex:19`](../../../projects/orchestrator/lib/workshop/setup/plan.ex#L19).

```elixir
@spec build(Inspect.inspection()) :: plan()
```

#### `Workshop.Setup.Plan.hash/1`

```elixir
def hash(p)
```

Implementação: [`plan.ex:72`](../../../projects/orchestrator/lib/workshop/setup/plan.ex#L72).

```elixir
@spec hash(plan()) :: String.t()
```

#### `Workshop.Setup.Plan.format_text/1`

```elixir
def format_text(p)
```

Implementação: [`plan.ex:78`](../../../projects/orchestrator/lib/workshop/setup/plan.ex#L78).

```elixir
@spec format_text(plan()) :: String.t()
```

#### `Workshop.Setup.Plan.verify/2`

```elixir
def verify(ci, op)
```

Implementação: [`plan.ex:105`](../../../projects/orchestrator/lib/workshop/setup/plan.ex#L105).

```elixir
@spec verify(Inspect.inspection(), plan()) :: %{drift: [String.t()], ok: boolean()}
```

