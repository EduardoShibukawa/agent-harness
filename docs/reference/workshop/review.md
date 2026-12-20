---
type: Reference
id: REF-WORKSHOP-REVIEW
title: "Workshop review — referência"
description: "Funções públicas, uso e notas de implementação do slice `review`."
rag_index: false
tags: [reference, workshop, review]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `review` — referência

Monta o corpo e o contrato de revisão do PR.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## `Workshop.Review.PrContract`

Fonte: [`../../../projects/orchestrator/lib/workshop/review/pr_contract.ex`](../../../projects/orchestrator/lib/workshop/review/pr_contract.ex).

Pure PR review contract (SPEC-H62 §5, AC-4): links intent/spec/task and every acceptance
  criterion to evidence bound to a commit hash, carries the risk class and the review tier
  it requires, what/why/risk/rollback and exactly one review question. It renders a local
  document only; nothing here pushes or merges (SPEC-H65: MVP never auto-merges).

### Funções públicas

#### `Workshop.Review.PrContract.new/1`

```elixir
def new(params)
```

Implementação: [`pr_contract.ex:20`](../../../projects/orchestrator/lib/workshop/review/pr_contract.ex#L20).

```elixir
@spec new(map()) :: {:ok, t()} | {:error, {:missing_fields, [atom()]}} | {:error, :same_actor}
```

#### `Workshop.Review.PrContract.review_tier/1`

```elixir
def review_tier(risk_class) when risk_class in [:high, :critical]
```

Implementação: [`pr_contract.ex:43`](../../../projects/orchestrator/lib/workshop/review/pr_contract.ex#L43).

```elixir
@spec review_tier(risk_class()) :: String.t()
```

#### `Workshop.Review.PrContract.body/1`

```elixir
def body(contract)
```

Implementação: [`pr_contract.ex:48`](../../../projects/orchestrator/lib/workshop/review/pr_contract.ex#L48).

```elixir
@spec body(t()) :: String.t()
```

