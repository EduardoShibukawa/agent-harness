---
type: Reference
id: REF-WORKSHOP-ROLES
title: "Workshop roles — referência"
description: "Funções públicas, uso e notas de implementação do slice `roles`."
rag_index: false
tags: [reference, workshop, roles]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `roles` — referência

Catálogo de papéis do agente e seus cards.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## `Workshop.Roles.Cards`

Fonte: [`../../../projects/orchestrator/lib/workshop/roles/cards.ex`](../../../projects/orchestrator/lib/workshop/roles/cards.ex).

Role cards for the seven ADLC lifecycle stages (SPEC-H65 §3, AC-4): each card names the
  stage's inputs, allowed capabilities (a subset of `Workshop.Capabilities.Registry`),
  deterministic checks, outputs, forbidden actions and the T7 eval task that measures the
  role. One pure module: definitions only, no runtime and no I/O. Eval tasks are reused
  across stages on purpose until measured role evals justify a split (AC-4: start small).

### Funções públicas

#### `Workshop.Roles.Cards.stages/0`

```elixir
def stages
```

Implementação: [`cards.ex:136`](../../../projects/orchestrator/lib/workshop/roles/cards.ex#L136).

```elixir
@spec stages() :: [stage()]
```

#### `Workshop.Roles.Cards.card/1`

```elixir
def card(stage) when stage in @stages
```

Implementação: [`cards.ex:140`](../../../projects/orchestrator/lib/workshop/roles/cards.ex#L140).

```elixir
@spec card(stage() | term()) :: card() | nil
```

#### `Workshop.Roles.Cards.cards/0`

```elixir
def cards
```

Implementação: [`cards.ex:145`](../../../projects/orchestrator/lib/workshop/roles/cards.ex#L145).

```elixir
@spec cards() :: [card()]
```

