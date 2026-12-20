---
type: Reference
id: REF-WORKSHOP-CORE
title: "Workshop core — referência"
description: "Funções públicas, uso e notas de implementação do slice `core`."
rag_index: false
tags: [reference, workshop, core]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `core` — referência

Workshop.Orchestrator, Workshop.Agent, Workshop.Goal, Workshop.Extensions e Workshop.Risk.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## Uso e implementação

```elixir
# Orquestrador: uma tarefa por workdir, inbox durável por task_id
{:ok, _} = Application.ensure_all_started(:workshop)
{:ok, orch} = Workshop.Orchestrator.start_link(event_log: Workshop.State.EventLog)
id = Workshop.Orchestrator.submit(%{prompt: "Crie hello.txt", workdir: "/tmp/w", model: model}, orch)
msgs = Workshop.Orchestrator.wait_task(id, 0, 120_000, orch)

# Agente embutido: ferramentas read/search/edit/write/terminal, trace em .traces/
{:ok, res} = Workshop.Agent.run("/tmp/w", prompt: "Crie hello.txt", model: model)

# Agente externo (mesmo formato de retorno)
Workshop.Agent.External.run("/tmp/w", command: "pi", prompt: "Crie hello.txt")
```

Implementação:

- `Workshop.Orchestrator` é um `GenServer`. Ele cria um `Task.Supervisor` próprio e dispara
  um processo por task. O inbox é um stream durável do `EventLog`; o isolamento é pelo campo
  `task_id` (não existe stream por task). `submit` grava `PROMPT.md` no workdir. `resume`
  relê eventos pendentes depois de um restart.
- `Workshop.Agent` chama uma API compatível com OpenAI (`OPENAI_API_KEY` ou keychain
  `openrouter_api_key`; base `OPENAI_API_BASE` ou `https://openrouter.ai/api/v1`). O loop
  tem limite de passos, fallback de resposta final, guardas contra `git restore/checkout/reset`
  e recusa de truncamento. Cada execução grava trace OTLP JSON em `.traces/` e um registro em
  `.storage/agent_runs.jsonl`.
- `Workshop.Goal` roda turnos do agente até o comando `--verify` passar ou acabar `--max-turns`,
  com estado em `.storage/goal.json`.
- `Workshop.Risk` e `Tasks.Policy` são funções puras de decisão; não fazem I/O.

## `Workshop.Agent`

Fonte: [`../../../projects/orchestrator/lib/workshop/agent.ex`](../../../projects/orchestrator/lib/workshop/agent.ex).

Built-in agent runtime using an OpenAI-compatible model API.

### Funções públicas

#### `Workshop.Agent.chat/2`

```elixir
def chat(messages, opts \\ [])
```

Implementação: [`agent.ex:30`](../../../projects/orchestrator/lib/workshop/agent.ex#L30).

#### `Workshop.Agent.turn/2`

```elixir
def turn(messages, opts \\ [])
```

Implementação: [`agent.ex:43`](../../../projects/orchestrator/lib/workshop/agent.ex#L43).

#### `Workshop.Agent.run_task/2`

```elixir
def run_task(workdir, opts \\ [])
```

Implementação: [`agent.ex:66`](../../../projects/orchestrator/lib/workshop/agent.ex#L66).

#### `Workshop.Agent.run/2`

```elixir
def run(workdir, opts \\ [])
```

Implementação: [`agent.ex:73`](../../../projects/orchestrator/lib/workshop/agent.ex#L73).

#### `Workshop.Agent.recent_runs/1`

```elixir
def recent_runs(path \\ ".storage/agent_runs.jsonl")
```

Implementação: [`agent.ex:473`](../../../projects/orchestrator/lib/workshop/agent.ex#L473).

#### `Workshop.Agent.compare/2`

```elixir
def compare(path_a, path_b)
```

Implementação: [`agent.ex:486`](../../../projects/orchestrator/lib/workshop/agent.ex#L486).

#### `Workshop.Agent.system_prompt/0`

```elixir
def system_prompt
```

Implementação: [`agent.ex:493`](../../../projects/orchestrator/lib/workshop/agent.ex#L493).

#### `Workshop.Agent.learn/1`

```elixir
def learn(path \\ ".storage/agent_runs.jsonl")
```

Implementação: [`agent.ex:495`](../../../projects/orchestrator/lib/workshop/agent.ex#L495).

## `Workshop.Application`

Fonte: [`../../../projects/orchestrator/lib/workshop/application.ex`](../../../projects/orchestrator/lib/workshop/application.ex).

Workshop application with supervision tree.
  Vertical slices add their own children under `lib/workshop/<slice>/`.

### Funções públicas

#### `Workshop.Application.start/2`

```elixir
def start(_type, _args)
```

Implementação: [`application.ex:10`](../../../projects/orchestrator/lib/workshop/application.ex#L10).

## `Workshop.Extensions`

Fonte: [`../../../projects/orchestrator/lib/workshop/extensions.ex`](../../../projects/orchestrator/lib/workshop/extensions.ex).

Minimal extension hook registry. Extensions can wrap or replace core behavior.

### Funções públicas

#### `Workshop.Extensions.start_link/1`

```elixir
def start_link(opts \\ [])
```

Implementação: [`extensions.ex:6`](../../../projects/orchestrator/lib/workshop/extensions.ex#L6).

#### `Workshop.Extensions.register/2`

```elixir
def register(event, fun) when is_function(fun, 1)
```

Implementação: [`extensions.ex:10`](../../../projects/orchestrator/lib/workshop/extensions.ex#L10).

#### `Workshop.Extensions.hooks/1`

```elixir
def hooks(event)
```

Implementação: [`extensions.ex:14`](../../../projects/orchestrator/lib/workshop/extensions.ex#L14).

#### `Workshop.Extensions.run/2`

```elixir
def run(event, value)
```

Implementação: [`extensions.ex:18`](../../../projects/orchestrator/lib/workshop/extensions.ex#L18).

#### `Workshop.Extensions.load/1`

```elixir
def load(dir)
```

Implementação: [`extensions.ex:37`](../../../projects/orchestrator/lib/workshop/extensions.ex#L37).

### Callbacks e funções internas

- [`init`](../../../projects/orchestrator/lib/workshop/extensions.ex#L52) — `def init(_opts)`
- [`handle_call`](../../../projects/orchestrator/lib/workshop/extensions.ex#L57) — `def handle_call({:register, event, fun}, _from, state)`

## `Workshop.Goal`

Fonte: [`../../../projects/orchestrator/lib/workshop/goal.ex`](../../../projects/orchestrator/lib/workshop/goal.ex).

### Funções públicas

#### `Workshop.Goal.is_complete?/1`

```elixir
def is_complete?(final)
```

Implementação: [`goal.ex:8`](../../../projects/orchestrator/lib/workshop/goal.ex#L8).

#### `Workshop.Goal.run_verify/2`

```elixir
def run_verify(verify, workdir)
```

Implementação: [`goal.ex:18`](../../../projects/orchestrator/lib/workshop/goal.ex#L18).

#### `Workshop.Goal.build_feedback/2`

```elixir
def build_feedback(verify_exit, verify_tail) when is_integer(verify_exit)
```

Implementação: [`goal.ex:38`](../../../projects/orchestrator/lib/workshop/goal.ex#L38).

#### `Workshop.Goal.completion?/3`

```elixir
def completion?(final, verify, workdir)
```

Implementação: [`goal.ex:58`](../../../projects/orchestrator/lib/workshop/goal.ex#L58).

## `Workshop.Orchestrator`

Fonte: [`../../../projects/orchestrator/lib/workshop/orchestrator.ex`](../../../projects/orchestrator/lib/workshop/orchestrator.ex).

Task orchestrator with inbox notifications and resume support.\n\nDesign gate (designgate) is owned by the harness; this module only dispatches.\nIntent contract (intent_contract) flows through specs and ADRs.\n

### Funções públicas

#### `Workshop.Orchestrator.start_link/1`

```elixir
def start_link(opts \\ [])
```

Implementação: [`orchestrator.ex:10`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L10).

#### `Workshop.Orchestrator.submit/2`

```elixir
def submit(spec, server \\ __MODULE__)
```

Implementação: [`orchestrator.ex:15`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L15).

#### `Workshop.Orchestrator.status/2`

```elixir
def status(task_id, server \\ __MODULE__)
```

Implementação: [`orchestrator.ex:19`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L19).

#### `Workshop.Orchestrator.inbox/2`

```elixir
def inbox(cursor \\ 0, server \\ __MODULE__)
```

Implementação: [`orchestrator.ex:23`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L23).

#### `Workshop.Orchestrator.inbox_task/3`

```elixir
def inbox_task(task_id, cursor \\ 0, server \\ __MODULE__)
```

Implementação: [`orchestrator.ex:27`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L27).

#### `Workshop.Orchestrator.wait_task/4`

```elixir
def wait_task(task_id, cursor \\ 0, timeout \\ 30_000, server \\ __MODULE__)
```

Implementação: [`orchestrator.ex:31`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L31).

#### `Workshop.Orchestrator.resume/1`

```elixir
def resume(server \\ __MODULE__)
```

Implementação: [`orchestrator.ex:36`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L36).

### Callbacks e funções internas

- [`init`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L41) — `def init(opts)`
- [`handle_continue`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L56) — `def handle_continue(:resume, state)`
- [`handle_call`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L62) — `def handle_call({:submit, spec}, _from, state)`
- [`handle_info`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L127) — `def handle_info({ref, result}, state) when is_reference(ref)`
- [`publish_inbox`](../../../projects/orchestrator/lib/workshop/orchestrator.ex#L299) — `def publish_inbox(event_log, msg)`

## `Workshop.Risk`

Fonte: [`../../../projects/orchestrator/lib/workshop/risk.ex`](../../../projects/orchestrator/lib/workshop/risk.ex).

Deterministic risk classification (SPEC-H65).

### Funções públicas

#### `Workshop.Risk.classify/1`

```elixir
def classify([])
```

Implementação: [`risk.ex:22`](../../../projects/orchestrator/lib/workshop/risk.ex#L22).

```elixir
@spec classify([String.t()]) :: :critical | :high | :medium | :low
```

