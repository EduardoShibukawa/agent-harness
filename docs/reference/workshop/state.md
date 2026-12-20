---
type: Reference
id: REF-WORKSHOP-STATE
title: "Workshop state — referência"
description: "Funções públicas, uso e notas de implementação do slice `state`."
rag_index: false
tags: [reference, workshop, state]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `state` — referência

Event log SQLite append-only, projeção de tasks, redação antes de persistir e resolução de path.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## Uso e implementação

```elixir
alias Workshop.State.{EventLog, Path}
db = Path.resolve()                        # .storage/orchestrator/state.db via git common dir
{:ok, ev} = EventLog.append("task:t1", 0, "task.submitted", %{task_id: "t1"}, %{actor: "owner"})
EventLog.append_next("orchestrator.tasks", "task.submitted", payload, meta)
```

Implementação:

- `EventLog` é um `GenServer` sobre SQLite (`exqlite`). Streams são append-only; cada append
  abre uma transação curta (`BEGIN IMMEDIATE`) e confere a versão esperada (concorrência
  otimista). `append_next/5` faz ler-última-versão + append na mesma transação, o que torna
  o `publish_inbox` atômico.
- `Redactor` chama `hkit-redact` por CLI antes de qualquer gravação. Nada é persistido sem
  passar pela redação; falha de redação vira erro, não gravação aberta.
- `Path.resolve/0` acha a raiz do repo com `git rev-parse --git-common-dir`; `state_db_path`
  explícito tem prioridade. Fora de um repo Git, exige path configurado.
- `Projection` calcula a view de task a partir dos eventos.

## `Workshop.State.EventLog`

Fonte: [`../../../projects/orchestrator/lib/workshop/state/event_log.ex`](../../../projects/orchestrator/lib/workshop/state/event_log.ex).

Append-only SQLite event log (GenServer single writer).

  Schema:
    events(
      event_id INTEGER PRIMARY KEY AUTOINCREMENT,
      stream_id TEXT,
      version INTEGER,
      type TEXT,
      payload TEXT,          -- JSON (redacted)
      trace_id TEXT NULL,
      span_id TEXT NULL,
      actor TEXT,
      payload_hash TEXT,     -- sha256 of canonical JSON (redacted)
      created_at TEXT        -- ISO8601 UTC
    )
  UNIQUE(stream_id, version)
  INDEX(stream_id, event_id)

  PRAGMAs: journal_mode=WAL, synchronous=NORMAL, busy_timeout=5000, foreign_keys=ON
  Writes: BEGIN IMMEDIATE, one short transaction per append.
  Optimistic concurrency: version checked inside transaction.
  Redaction: every string in payload is redacted via Workshop.State.Redactor Port
  before insert; fail-closed on redactor unavailability.

### Funções públicas

#### `Workshop.State.EventLog.start_link/1`

```elixir
def start_link(opts \\ [])
```

Implementação: [`event_log.ex:36`](../../../projects/orchestrator/lib/workshop/state/event_log.ex#L36).

```elixir
@spec start_link(keyword) :: GenServer.on_start()
```

#### `Workshop.State.EventLog.append/6`

```elixir
def append(stream_id, expected_version, type, payload, meta \\ %{}, name \\ __MODULE__)
```

Implementação: [`event_log.ex:48`](../../../projects/orchestrator/lib/workshop/state/event_log.ex#L48).

```elixir
@spec append(String.t(), non_neg_integer, String.t(), map, map, atom() | pid()) :: {:ok, map} | {:error, :version_conflict | :redactor_unavailable}
```

#### `Workshop.State.EventLog.append_next/5`

```elixir
def append_next(stream_id, type, payload, meta \\ %{}, name \\ __MODULE__)
```

Implementação: [`event_log.ex:54`](../../../projects/orchestrator/lib/workshop/state/event_log.ex#L54).

```elixir
@spec append_next(String.t(), String.t(), map, map, atom() | pid()) :: {:ok, map} | {:error, :redactor_unavailable}
```

#### `Workshop.State.EventLog.read_stream/2`

```elixir
def read_stream(stream_id, name \\ __MODULE__)
```

Implementação: [`event_log.ex:59`](../../../projects/orchestrator/lib/workshop/state/event_log.ex#L59).

```elixir
@spec read_stream(String.t(), atom() | pid()) :: {:ok, [map]} | {:error, term}
```

#### `Workshop.State.EventLog.read_all/2`

```elixir
def read_all(after_event_id, name \\ __MODULE__)
```

Implementação: [`event_log.ex:64`](../../../projects/orchestrator/lib/workshop/state/event_log.ex#L64).

```elixir
@spec read_all(non_neg_integer, atom() | pid()) :: {:ok, [map]} | {:error, term}
```

### Callbacks e funções internas

- [`init`](../../../projects/orchestrator/lib/workshop/state/event_log.ex#L69) — `def init(state)`
- [`handle_call`](../../../projects/orchestrator/lib/workshop/state/event_log.ex#L89) — `def handle_call({:append, stream_id, expected_version, type, payload, meta}, _from, state)`

## `Workshop.State.Path`

Fonte: [`../../../projects/orchestrator/lib/workshop/state/path.ex`](../../../projects/orchestrator/lib/workshop/state/path.ex).

Resolves the absolute path for the SQLite event log database.

  The default is the main checkout's `.storage/orchestrator/state.db`,
  resolved via `git rev-parse --path-format=absolute --git-common-dir`
  (never a per-worktree relative path).
  Configurable via `Application.get_env(:workshop, :state_db_path)`
  or `WORKSHOP_STATE_DB_PATH` env var.

### Funções públicas

#### `Workshop.State.Path.default/0`

```elixir
def default
```

Implementação: [`path.ex:17`](../../../projects/orchestrator/lib/workshop/state/path.ex#L17).

```elixir
@spec default() :: path
```

#### `Workshop.State.Path.ensure_dir/1`

```elixir
def ensure_dir(db_path)
```

Implementação: [`path.ex:59`](../../../projects/orchestrator/lib/workshop/state/path.ex#L59).

```elixir
@spec ensure_dir(path) :: :ok | {:error, term}
```

#### `Workshop.State.Path.data_ml_dir/0`

```elixir
def data_ml_dir
```

Implementação: [`path.ex:65`](../../../projects/orchestrator/lib/workshop/state/path.ex#L65).

```elixir
@spec data_ml_dir() :: String.t()
```

## `Workshop.State.Projection`

Fonte: [`../../../projects/orchestrator/lib/workshop/state/projection.ex`](../../../projects/orchestrator/lib/workshop/state/projection.ex).

Pure event folding into a task view.
  The view is derived state, never a source of truth.

### Funções públicas

#### `Workshop.State.Projection.apply_event/2`

```elixir
def apply_event(view, event)
```

Implementação: [`projection.ex:42`](../../../projects/orchestrator/lib/workshop/state/projection.ex#L42).

```elixir
@spec apply_event(task_view(), event()) :: task_view()
```

#### `Workshop.State.Projection.rebuild/1`

```elixir
def rebuild(events)
```

Implementação: [`projection.ex:85`](../../../projects/orchestrator/lib/workshop/state/projection.ex#L85).

```elixir
@spec rebuild([event()]) :: task_view()
```

### Callbacks e funções internas

- [`init`](../../../projects/orchestrator/lib/workshop/state/projection.ex#L30) — `def init(task_id)`

## `Workshop.State.Redactor`

Fonte: [`../../../projects/orchestrator/lib/workshop/state/redactor.ex`](../../../projects/orchestrator/lib/workshop/state/redactor.ex).

Long-lived Port to `hkit-redact --jsonl` (configurable command).
  Redacts every string in a payload before EventLog insert.
  Fail-closed: if the redactor is unavailable, append returns error and nothing is written.

### Funções públicas

#### `Workshop.State.Redactor.start_link/1`

```elixir
def start_link(opts \\ [])
```

Implementação: [`redactor.ex:14`](../../../projects/orchestrator/lib/workshop/state/redactor.ex#L14).

```elixir
@spec start_link(keyword()) :: GenServer.on_start()
```

#### `Workshop.State.Redactor.redact/2`

```elixir
def redact(payload, name \\ __MODULE__)
```

Implementação: [`redactor.ex:22`](../../../projects/orchestrator/lib/workshop/state/redactor.ex#L22).

```elixir
@spec redact(payload(), atom() | pid()) :: {:ok, payload()} | {:error, :redactor_unavailable}
```

### Callbacks e funções internas

- [`init`](../../../projects/orchestrator/lib/workshop/state/redactor.ex#L27) — `def init(%{command: command} = state)`
- [`handle_call`](../../../projects/orchestrator/lib/workshop/state/redactor.ex#L38) — `def handle_call({:redact, payload}, _from, %{port: port} = state)`
- [`handle_info`](../../../projects/orchestrator/lib/workshop/state/redactor.ex#L65) — `def handle_info({:EXIT, _port, _reason}, state)`
- [`terminate`](../../../projects/orchestrator/lib/workshop/state/redactor.ex#L71) — `def terminate(_reason, %{port: port}) when is_port(port)`

