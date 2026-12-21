---
type: Reference
id: REF-WORKSHOP-ESCALATION
title: "Workshop escalation — referência"
description: "Funções públicas, uso e notas de implementação do slice `escalation`."
rag_index: false
tags: [reference, workshop, escalation]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `escalation` — referência

Pacote de escalação e fila limitada a 5 itens com resposta humana.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## Uso e implementação

```elixir
Workshop.Escalation.Queue.answer(event_log, escalation_id, "resume", %{actor: "owner"})
```

Implementação:

- `Packet` monta o pacote de escalação com o contexto que o humano precisa para decidir.
- `Queue` usa o `EventLog` e limita a fila (o limite pausa novos despachos; não descarta
  itens). A resposta humana é gravada por `mix workshop.answer <id> resume|close --actor <nome>`
  ou por `record_merge` quando há `--merged` e `--task-id`.
- O workshop nunca grava `merge.recorded` sozinho: só o comando humano grava.

## `Workshop.Escalation.Packet`

Fonte: [`../../../projects/orchestrator/lib/workshop/escalation/packet.ex`](../../../projects/orchestrator/lib/workshop/escalation/packet.ex).

Pure escalation packet with required fields and completeness check.

  Fields per SPEC-H62 §5:
  - question: the single decision question for the human
  - options: allowed answers (e.g., ["resume", "close"])
  - recommendation: implementer's recommended action with rationale
  - summary: short context (what, why, risk, rollback)
  - spec_links: list of {spec_id, section} tuples
  - task_links: list of task_ids
  - evidence_hashes: list of receipt/event hashes
  - diff_refs: list of artifact refs (blake3 hashes)
  - paths_tried: list of approaches attempted
  - risk: :low | :medium | :high | :critical
  - rollback: description of rollback procedure
  - deadline: ISO8601 UTC when this escalation expires

  An incomplete packet cannot be opened (fail-closed).

### Funções públicas

#### `Workshop.Escalation.Packet.new/1`

```elixir
def new(params)
```

Implementação: [`packet.ex:57`](../../../projects/orchestrator/lib/workshop/escalation/packet.ex#L57).

```elixir
@spec new(map()) :: {:ok, t()} | {:error, :missing_fields, [atom()]}
```

#### `Workshop.Escalation.Packet.completeness/1`

```elixir
def completeness(packet)
```

Implementação: [`packet.ex:70`](../../../projects/orchestrator/lib/workshop/escalation/packet.ex#L70).

```elixir
@spec completeness(t()) :: {:ok, :complete} | {:error, :incomplete, [atom()]}
```

#### `Workshop.Escalation.Packet.validate_deadline/1`

```elixir
def validate_deadline(deadline_str)
```

Implementação: [`packet.ex:92`](../../../projects/orchestrator/lib/workshop/escalation/packet.ex#L92).

```elixir
@spec validate_deadline(String.t()) :: {:ok, DateTime.t()} | {:error, :invalid_deadline}
```

#### `Workshop.Escalation.Packet.is_expired/1`

```elixir
def is_expired(packet)
```

Implementação: [`packet.ex:100`](../../../projects/orchestrator/lib/workshop/escalation/packet.ex#L100).

```elixir
@spec is_expired(t()) :: boolean()
```

## `Workshop.Escalation.Queue`

Fonte: [`../../../projects/orchestrator/lib/workshop/escalation/queue.ex`](../../../projects/orchestrator/lib/workshop/escalation/queue.ex).

Bounded escalation queue with open/answer events.

  Max 5 open escalations. When full, `dispatch_allowed?/0` is false (dispatch pauses,
  nothing dropped). Answer `resume` re-enters `running` with a new attempt; `close`
  moves the task to `closed`.

  Events:
  - `escalation.opened` — payload: %{packet, task_id, escalation_id}
  - `escalation.answered` — payload: %{escalation_id, answer: "resume" | "close", actor}

  The queue is pure — events are appended to the event log by the caller.

### Funções públicas

#### `Workshop.Escalation.Queue.count_open/1`

```elixir
def count_open(events)
```

Implementação: [`queue.ex:32`](../../../projects/orchestrator/lib/workshop/escalation/queue.ex#L32).

```elixir
@spec count_open([map()]) :: non_neg_integer()
```

#### `Workshop.Escalation.Queue.dispatch_allowed?/1`

```elixir
def dispatch_allowed?(events)
```

Implementação: [`queue.ex:46`](../../../projects/orchestrator/lib/workshop/escalation/queue.ex#L46).

```elixir
@spec dispatch_allowed?([map()]) :: boolean()
```

#### `Workshop.Escalation.Queue.open/4`

```elixir
def open(event_log_name, task_id, packet, meta \\ %{})
```

Implementação: [`queue.ex:62`](../../../projects/orchestrator/lib/workshop/escalation/queue.ex#L62).

```elixir
@spec open( # event_log_name atom() | pid(), # task_id String.t(), # packet Packet.t(), # meta: %{actor, trace_id, span_id} map() ) :: {:ok, String.t()} | {:error, :incomplete_packet | :event_log_error} 
```

#### `Workshop.Escalation.Queue.answer/4`

```elixir
def answer(event_log_name, escalation_id, answer, meta \\ %{})
```

Implementação: [`queue.ex:129`](../../../projects/orchestrator/lib/workshop/escalation/queue.ex#L129).

```elixir
@spec answer( # event_log_name atom() | pid(), # escalation_id String.t(), # answer: "resume" | "close" String.t(), # meta: %{actor, trace_id, span_id} map() ) :: {:ok, :resume | :close} | {:error, :not_found | :already_answered | :invalid_answer | :actor_required | :event_log_error} 
```

#### `Workshop.Escalation.Queue.get_open_escalations/1`

```elixir
def get_open_escalations(events)
```

Implementação: [`queue.ex:224`](../../../projects/orchestrator/lib/workshop/escalation/queue.ex#L224).

```elixir
@spec get_open_escalations([map()]) :: [escalation_record()]
```

#### `Workshop.Escalation.Queue.get_escalation_state/2`

```elixir
def get_escalation_state(escalation_id, events)
```

Implementação: [`queue.ex:255`](../../../projects/orchestrator/lib/workshop/escalation/queue.ex#L255).

```elixir
@spec get_escalation_state(String.t(), [map()]) :: {:ok, escalation_state()} | {:error, :not_found}
```

