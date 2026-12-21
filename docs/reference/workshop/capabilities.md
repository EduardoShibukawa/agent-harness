---
type: Reference
id: REF-WORKSHOP-CAPABILITIES
title: "Workshop capabilities — referência"
description: "Funções públicas, uso e notas de implementação do slice `capabilities`."
rag_index: false
tags: [reference, workshop, capabilities]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `capabilities` — referência

API de capabilities em modo código: registro versionado, envelope, recibo e operações de repo/sistema.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## `Workshop.Capabilities.Envelope`

Fonte: [`../../../projects/orchestrator/lib/workshop/capabilities/envelope.ex`](../../../projects/orchestrator/lib/workshop/capabilities/envelope.ex).

Capability call envelope (request/response).
  Error codes: CAP_UNKNOWN, CAP_VERSION, SCOPE_DENIED, INVALID_ARGS, TIMEOUT,
               HARNESS_FAILED, SANDBOX_DENIED, INTERNAL

### Funções públicas

#### `Workshop.Capabilities.Envelope.valid_error_code?/1`

```elixir
def valid_error_code?(code)
```

Implementação: [`envelope.ex:58`](../../../projects/orchestrator/lib/workshop/capabilities/envelope.ex#L58).

```elixir
@spec valid_error_code?(atom()) :: boolean()
```

#### `Workshop.Capabilities.Envelope.decode_request/1`

```elixir
def decode_request(%{"id" => id, "cap" => cap, "v" => v, "args" => args} = m) when is_binary(id) and is_binary(cap) and is_integer(v) and v >= 0 and is_map(args)
```

Implementação: [`envelope.ex:61`](../../../projects/orchestrator/lib/workshop/capabilities/envelope.ex#L61).

```elixir
@spec decode_request(map()) :: {:ok, request()} | {:error, {:invalid_request, String.t()}}
```

#### `Workshop.Capabilities.Envelope.encode_ok/3`

```elixir
def encode_ok(id, result, receipt)
```

Implementação: [`envelope.ex:69`](../../../projects/orchestrator/lib/workshop/capabilities/envelope.ex#L69).

```elixir
@spec encode_ok(String.t(), term(), String.t()) :: response_ok()
```

#### `Workshop.Capabilities.Envelope.encode_error/5`

```elixir
def encode_error(id, code, message, retryable, hint \\ nil)
```

Implementação: [`envelope.ex:80`](../../../projects/orchestrator/lib/workshop/capabilities/envelope.ex#L80).

```elixir
@spec encode_error(String.t(), error_code(), String.t(), boolean(), String.t() | nil) :: response_error()
```

#### `Workshop.Capabilities.Envelope.validate_args/2`

```elixir
def validate_args(args, schema)
```

Implementação: [`envelope.ex:94`](../../../projects/orchestrator/lib/workshop/capabilities/envelope.ex#L94).

```elixir
@spec validate_args(map(), map()) :: :ok | {:error, {:invalid_args, String.t()}}
```

## `Workshop.Capabilities.Receipt`

Fonte: [`../../../projects/orchestrator/lib/workshop/capabilities/receipt.ex`](../../../projects/orchestrator/lib/workshop/capabilities/receipt.ex).

Capability call receipts and artifact storage.

### Funções públicas

#### `Workshop.Capabilities.Receipt.store_artifact/2`

```elixir
def store_artifact(result, base_dir)
```

Implementação: [`receipt.ex:13`](../../../projects/orchestrator/lib/workshop/capabilities/receipt.ex#L13).

```elixir
@spec store_artifact(term(), String.t()) :: {:ok, String.t()} | {:error, term}
```

#### `Workshop.Capabilities.Receipt.maybe_store_artifact/2`

```elixir
def maybe_store_artifact(result, base_dir)
```

Implementação: [`receipt.ex:29`](../../../projects/orchestrator/lib/workshop/capabilities/receipt.ex#L29).

```elixir
@spec maybe_store_artifact(term(), String.t()) :: {:ok, {term(), String.t() | nil}} | {:error, term}
```

#### `Workshop.Capabilities.Receipt.load_artifact/2`

```elixir
def load_artifact(hash, base_dir)
```

Implementação: [`receipt.ex:44`](../../../projects/orchestrator/lib/workshop/capabilities/receipt.ex#L44).

```elixir
@spec load_artifact(String.t(), String.t()) :: {:ok, term} | {:error, term}
```

#### `Workshop.Capabilities.Receipt.log_call/8`

```elixir
def log_call(nil, _actor, _task_id, _cap_name, _version, _args, _status, _receipt_hash)
```

Implementação: [`receipt.ex:73`](../../../projects/orchestrator/lib/workshop/capabilities/receipt.ex#L73).

```elixir
@spec log_call( atom() | pid(), String.t(), String.t(), String.t(), non_neg_integer(), map(), :ok | {:error, String.t()}, String.t() ) :: {:ok, map} | {:error, term}
```

## `Workshop.Capabilities.Registry`

Fonte: [`../../../projects/orchestrator/lib/workshop/capabilities/registry.ex`](../../../projects/orchestrator/lib/workshop/capabilities/registry.ex).

Capability registry with a single public entry point: call/2.

### Funções públicas

#### `Workshop.Capabilities.Registry.get/2`

```elixir
def get(name, version)
```

Implementação: [`registry.ex:84`](../../../projects/orchestrator/lib/workshop/capabilities/registry.ex#L84).

#### `Workshop.Capabilities.Registry.validate_args/2`

```elixir
def validate_args(capability, args)
```

Implementação: [`registry.ex:92`](../../../projects/orchestrator/lib/workshop/capabilities/registry.ex#L92).

#### `Workshop.Capabilities.Registry.call/2`

```elixir
def call(request, ctx)
```

Implementação: [`registry.ex:95`](../../../projects/orchestrator/lib/workshop/capabilities/registry.ex#L95).

```elixir
@spec call(map(), ctx()) :: Envelope.response()
```

## `Workshop.Capabilities.Repo`

Fonte: [`../../../projects/orchestrator/lib/workshop/capabilities/repo.ex`](../../../projects/orchestrator/lib/workshop/capabilities/repo.ex).

Read-only repository capabilities.
  Symlinks are rejected entirely (MVP scope).

### Funções públicas

#### `Workshop.Capabilities.Repo.read_file/3`

```elixir
def read_file(worktree, version, args)
```

Implementação: [`repo.ex:10`](../../../projects/orchestrator/lib/workshop/capabilities/repo.ex#L10).

#### `Workshop.Capabilities.Repo.write_file/3`

```elixir
def write_file(worktree, version, args)
```

Implementação: [`repo.ex:22`](../../../projects/orchestrator/lib/workshop/capabilities/repo.ex#L22).

#### `Workshop.Capabilities.Repo.terminal/3`

```elixir
def terminal(worktree, version, args)
```

Implementação: [`repo.ex:71`](../../../projects/orchestrator/lib/workshop/capabilities/repo.ex#L71).

#### `Workshop.Capabilities.Repo.search/2`

```elixir
def search(worktree, args)
```

Implementação: [`repo.ex:98`](../../../projects/orchestrator/lib/workshop/capabilities/repo.ex#L98).

#### `Workshop.Capabilities.Repo.task_get/3`

```elixir
def task_get(_worktree, args, log)
```

Implementação: [`repo.ex:109`](../../../projects/orchestrator/lib/workshop/capabilities/repo.ex#L109).

