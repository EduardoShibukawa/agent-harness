---
type: Reference
id: REF-WORKSHOP-TASKS
title: "Workshop tasks — referência"
description: "Funções públicas, uso e notas de implementação do slice `tasks`."
rag_index: false
tags: [reference, workshop, tasks]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `tasks` — referência

Supervisor e runner de tentativas por task, com política de risco e limites.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## Uso e implementação

```elixir
alias Workshop.Tasks.Policy
Policy.caps(:low)                          # %{attempts: 3, wall_minutes: 30, requires_approval: false}
Policy.autonomy(:critical, [])             # :l1
Policy.autonomy(:low, l3_allowed: true, regret_free_merge_rate: 0.99, sample_size: 50) # :l3
Policy.autonomy(:l4, [])                   # {:error, :L4_HARD_OFF}
Policy.audit?(...)                         # amostragem de auditoria humana
```

Implementação:

- `Policy` é pura: recebe uma view de task e o resultado da última tentativa e devolve
  `:retry | :escalate | :done | :failed`. Não grava estado.
- Limites por risco: `low` 3 tentativas/30 min; `medium` 2/60; `high` e `critical` 1/60 e
  exigem `approved_by` antes de efeito. Risco ausente vira `:high` (fail-closed).
- Autonomia: `critical`/desconhecido → L1; outros → L2. L3 só com `l3_allowed` e evidência
  medida; L4 sempre `{:error, :L4_HARD_OFF}`.
- `Supervisor` e `Runner` são supervisionados por `Workshop.Application`; cada tentativa
  roda em processo próprio e publica eventos no `EventLog`.

## `Workshop.Tasks.Policy`

Fonte: [`../../../projects/orchestrator/lib/workshop/tasks/policy.ex`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex).

Pure retry/timeout/escalation policy by risk class.

  Caps (SPEC-H62 §5, §8; SPEC-H65 §2.1 fail-closed):
    low      — 3 attempts, 30 min wall budget
    medium   — 2 attempts, 60 min wall budget
    high     — requires `approved_by` before effect, then 1 attempt, 60 min wall budget
    critical — requires `approved_by` before effect, then 1 attempt, 60 min wall budget

  `next/2` decides the next action given a task view and the last attempt outcome.
  No I/O, no side effects — pure decision function.

  Autonomy (SPEC-H61 §4.1, AC-3/AC-4): `autonomy/2` maps a risk class plus measured
  outcomes and explicit switches to L1-L4. Critical/high/medium never auto-merge; low
  reaches L3 only when the owner flag `l3_allowed` is true and measured evidence
  (`regret_free_merge_rate >= target`, `sample_size >= min_sample`) is sufficient.
  L4 is hard-off and an unknown risk class fails closed to L1.

### Funções públicas

#### `Workshop.Tasks.Policy.risk_class/1`

```elixir
def risk_class(view)
```

Implementação: [`policy.ex:34`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex#L34).

```elixir
@spec risk_class(task_view()) :: risk_class()
```

#### `Workshop.Tasks.Policy.caps/1`

```elixir
def caps(:low)
```

Implementação: [`policy.ex:46`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex#L46).

```elixir
@spec caps(risk_class()) :: %{ attempts: pos_integer(), wall_minutes: pos_integer(), requires_approval: boolean() }
```

#### `Workshop.Tasks.Policy.approved?/1`

```elixir
def approved?(view)
```

Implementação: [`policy.ex:63`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex#L63).

```elixir
@spec approved?(task_view()) :: boolean()
```

#### `Workshop.Tasks.Policy.attempt_number/1`

```elixir
def attempt_number(view)
```

Implementação: [`policy.ex:68`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex#L68).

```elixir
@spec attempt_number(task_view()) :: non_neg_integer()
```

#### `Workshop.Tasks.Policy.wall_elapsed_minutes/1`

```elixir
def wall_elapsed_minutes(view)
```

Implementação: [`policy.ex:73`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex#L73).

```elixir
@spec wall_elapsed_minutes(task_view()) :: non_neg_integer()
```

#### `Workshop.Tasks.Policy.next/2`

```elixir
def next(view, outcome)
```

Implementação: [`policy.ex:78`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex#L78).

```elixir
@spec next(task_view(), attempt_outcome()) :: decision()
```

#### `Workshop.Tasks.Policy.timeout_ms/1`

```elixir
def timeout_ms(rc)
```

Implementação: [`policy.ex:108`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex#L108).

```elixir
@spec timeout_ms(risk_class()) :: pos_integer()
```

#### `Workshop.Tasks.Policy.autonomy/2`

```elixir
def autonomy(risk, opts \\ [])
```

Implementação: [`policy.ex:124`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex#L124).

```elixir
@spec autonomy(term(), keyword() | map()) :: autonomy_level() | {:error, :L4_HARD_OFF}
```

#### `Workshop.Tasks.Policy.auto_merge?/2`

```elixir
def auto_merge?(risk, opts \\ [])
```

Implementação: [`policy.ex:141`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex#L141).

```elixir
@spec auto_merge?(term(), keyword() | map()) :: boolean()
```

#### `Workshop.Tasks.Policy.audit_required?/2`

```elixir
def audit_required?(id, rate \\ 0.1) when is_binary(id) and is_number(rate)
```

Implementação: [`policy.ex:152`](../../../projects/orchestrator/lib/workshop/tasks/policy.ex#L152).

```elixir
@spec audit_required?(String.t(), float()) :: boolean()
```

## `Workshop.Tasks.Runner`

Fonte: [`../../../projects/orchestrator/lib/workshop/tasks/runner.ex`](../../../projects/orchestrator/lib/workshop/tasks/runner.ex).

Task runner — executes one task attempt under a wall-clock timeout.

  Responsibilities:
  - Reads the current task view from the event log (via Projection)
  - Runs the provided work function with a timeout
  - Appends attempt.started / attempt.finished / attempt.timed_out events
  - Appends escalation events when policy decides to escalate
  - Holds NO durable truth — crash → Supervisor restart reloads from events

  The work function receives the task_view and must return {:ok, result} | {:error, reason}.

### Funções públicas

#### `Workshop.Tasks.Runner.run/4`

```elixir
def run(task_id, event_log_name, work_fun, meta \\ %{})
```

Implementação: [`runner.ex:36`](../../../projects/orchestrator/lib/workshop/tasks/runner.ex#L36).

```elixir
@spec run( # task_id String.t(), # event_log_name atom() | pid(), # work function work_fun(), # meta: %{actor, trace_id, span_id, test_timeout_ms} map() ) :: {:ok, term} | {:error, :timeout | :work_failed | :event_log_error | :projection_error} 
```

## `Workshop.Tasks.Supervisor`

Fonte: [`../../../projects/orchestrator/lib/workshop/tasks/supervisor.ex`](../../../projects/orchestrator/lib/workshop/tasks/supervisor.ex).

DynamicSupervisor for task runners — one worker per task attempt.

  The supervisor starts a `Workshop.Tasks.Runner` task (not a GenServer) for each
  task attempt. The runner reads its task from the event log, runs the work
  function under a wall timeout, appends events, and holds no durable truth.
  Crash → supervisor restart reloads from events.

  Public API:
  - `start_task/4` — starts a new task attempt, returns {:ok, runner_ref} | {:error, reason}
  - `child_spec/1` — for inclusion in the application supervision tree

### Funções públicas

#### `Workshop.Tasks.Supervisor.start_link/1`

```elixir
def start_link(opts \\ [])
```

Implementação: [`supervisor.ex:24`](../../../projects/orchestrator/lib/workshop/tasks/supervisor.ex#L24).

```elixir
@spec start_link(keyword) :: Supervisor.on_start()
```

#### `Workshop.Tasks.Supervisor.start_task/4`

```elixir
def start_task(task_id, work_fun, meta \\ %{}, supervisor \\ __MODULE__)
```

Implementação: [`supervisor.ex:49`](../../../projects/orchestrator/lib/workshop/tasks/supervisor.ex#L49).

```elixir
@spec start_task( # task_id String.t(), # work function Runner.work_fun(), # meta: %{actor, trace_id, span_id, risk_class, approved_by, wall_elapsed_minutes} map(), # supervisor name atom() | pid() ) :: {:ok, Task.t()} | {:error, :escalated | :event_log_error | :projection_error | :no_supervisor} 
```

### Callbacks e funções internas

- [`init`](../../../projects/orchestrator/lib/workshop/tasks/supervisor.ex#L32) — `def init(%{event_log_name: _event_log_name})`

