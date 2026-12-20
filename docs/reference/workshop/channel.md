---
type: Reference
id: REF-WORKSHOP-CHANNEL
title: "Workshop channel — referência"
description: "Funções públicas, uso e notas de implementação do slice `channel`."
rag_index: false
tags: [reference, workshop, channel]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `channel` — referência

Canal owner-run entre agentes: broker, fila, tokens de dispatch, peers, worktrees e observação.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## Uso e implementação

```bash
mix workshop.channel mint --task-id T1 --role implementer --job edit
mix workshop.channel serve
mix workshop.channel install-launchd
```

Implementação:

- `serve` escuta num Unix domain socket (`~/Library/Application Support/hkit/channel/channel.sock`,
  modo `0600`), valida o peer e encaminha uma linha JSON `{"token": ..., "request": {...}}`
  ao `Broker`, devolvendo um recibo JSON.
- `Token.mint/2` cria token de dispatch de uso único com claims (`task_id`, `role`,
  `dispatch_id`, `job_kinds`) e TTL opcional.
- `Broker` valida o pedido, consome o token, confere a árvore fixada (`TrustedTree`), limita
  jobs abertos, redige antes de persistir, executa uma vez e reproduz após restart o que foi
  aceito mas ficou sem resultado. Tudo vira evento no `EventLog`.
- `install-launchd` só gera/copia o plist; nunca roda `launchctl`.
- `install-launchd` e `serve` são comandos do owner; agentes não iniciam o servidor.

## `Workshop.Channel.Broker`

Fonte: [`../../../projects/orchestrator/lib/workshop/channel/broker.ex`](../../../projects/orchestrator/lib/workshop/channel/broker.ex).

Owner-run execution broker (SPEC-H67 T04): validate the request, consume the
  dispatch token, check the pinned tree, bound the open jobs, redact before
  persisting, run once, and replay accepted-but-unresulted work after a restart.

### Funções públicas

#### `Workshop.Channel.Broker.start_link/1`

```elixir
def start_link(opts \\ [])
```

Implementação: [`broker.ex:14`](../../../projects/orchestrator/lib/workshop/channel/broker.ex#L14).

```elixir
@spec start_link(keyword()) :: GenServer.on_start()
```

#### `Workshop.Channel.Broker.submit/3`

```elixir
def submit(request, token, opts \\ [])
```

Implementação: [`broker.ex:18`](../../../projects/orchestrator/lib/workshop/channel/broker.ex#L18).

```elixir
@spec submit(map(), String.t(), keyword()) :: {:ok, map()} | {:error, atom()}
```

### Callbacks e funções internas

- [`init`](../../../projects/orchestrator/lib/workshop/channel/broker.ex#L27) — `def init(opts)`
- [`handle_call`](../../../projects/orchestrator/lib/workshop/channel/broker.ex#L48) — `def handle_call({:submit, request, token, opts}, from, state)`
- [`handle_info`](../../../projects/orchestrator/lib/workshop/channel/broker.ex#L66) — `def handle_info({:job_done, msg_id, exec_result}, state)`

## `Workshop.Channel.DenialSuite`

Fonte: [`../../../projects/orchestrator/lib/workshop/channel/denial_suite.ex`](../../../projects/orchestrator/lib/workshop/channel/denial_suite.ex).

Executes the frozen denial suite from the pinned trusted tree only (SPEC-H67 T06 / AC-10).

  `run/2` runs `mix test test/workshop/sandbox/denial_test.exs` in `ctx.pinned_repo` via
  MuonTrap (process-group kill) with a minimal allowlisted environment and the registry job's
  wall timeout. It returns `{:ok, receipt}` and never raises on a non-zero exit; a timeout is
  a FAIL receipt. PASS requires exit 0, the `9 tests, 0 failures` summary, and at least nine
  `branch=seatbelt` lines.

### Funções públicas

#### `Workshop.Channel.DenialSuite.run/2`

```elixir
def run(_job, ctx)
```

Implementação: [`denial_suite.ex:22`](../../../projects/orchestrator/lib/workshop/channel/denial_suite.ex#L22).

```elixir
@spec run(map(), map()) :: {:ok, map()}
```

## `Workshop.Channel.Observe`

Fonte: [`../../../projects/orchestrator/lib/workshop/channel/observe.ex`](../../../projects/orchestrator/lib/workshop/channel/observe.ex).

Pure workshop.channel span and event helpers (SPEC-H67 §4.7).

### Funções públicas

#### `Workshop.Channel.Observe.start/2`

```elixir
def start(job, trace)
```

Implementação: [`observe.ex:11`](../../../projects/orchestrator/lib/workshop/channel/observe.ex#L11).

```elixir
@spec start(map(), map()) :: Span.span()
```

#### `Workshop.Channel.Observe.finish/2`

```elixir
def finish(span, outcome)
```

Implementação: [`observe.ex:22`](../../../projects/orchestrator/lib/workshop/channel/observe.ex#L22).

```elixir
@spec finish(Span.span(), map()) :: Span.span()
```

#### `Workshop.Channel.Observe.child_context/1`

```elixir
def child_context(span)
```

Implementação: [`observe.ex:41`](../../../projects/orchestrator/lib/workshop/channel/observe.ex#L41).

```elixir
@spec child_context(Span.span()) :: %{ trace_id: String.t(), parent_span_id: String.t(), traceparent: String.t() }
```

#### `Workshop.Channel.Observe.event_payload/2`

```elixir
def event_payload(job, outcome)
```

Implementação: [`observe.ex:51`](../../../projects/orchestrator/lib/workshop/channel/observe.ex#L51).

```elixir
@spec event_payload(map(), map()) :: %{String.t() => String.t() | map()}
```

## `Workshop.Channel.Peer`

Fonte: [`../../../projects/orchestrator/lib/workshop/channel/peer.ex`](../../../projects/orchestrator/lib/workshop/channel/peer.ex).

Peer identity gate for the channel: an allowlist on the owner uid plus a
  filesystem second gate on the socket and its directory.

  Peer credentials come from the transport; this module only decides. It never
  wraps `getpeereid` and never opens the socket.

### Funções públicas

#### `Workshop.Channel.Peer.owner_uid/0`

```elixir
def owner_uid
```

Implementação: [`peer.ex:11`](../../../projects/orchestrator/lib/workshop/channel/peer.ex#L11).

```elixir
@spec owner_uid() :: non_neg_integer()
```

#### `Workshop.Channel.Peer.authorize/2`

```elixir
def authorize(peer_uid, owner_uid \\ owner_uid())
```

Implementação: [`peer.ex:17`](../../../projects/orchestrator/lib/workshop/channel/peer.ex#L17).

```elixir
@spec authorize(non_neg_integer(), non_neg_integer()) :: :ok | {:error, :CHANNEL_PEER_DENIED}
```

#### `Workshop.Channel.Peer.socket_permissions_ok?/1`

```elixir
def socket_permissions_ok?(path)
```

Implementação: [`peer.ex:22`](../../../projects/orchestrator/lib/workshop/channel/peer.ex#L22).

```elixir
@spec socket_permissions_ok?(Path.t()) :: boolean()
```

## `Workshop.Channel.Registry`

Fonte: [`../../../projects/orchestrator/lib/workshop/channel/registry.ex`](../../../projects/orchestrator/lib/workshop/channel/registry.ex).

Closed job registry for the execution broker (SPEC-H67 F1 / AC-1).

  Pure module: no I/O, no processes. `validate/1` accepts a request map with string
  keys and returns the normalised job, or `{:error, :CHANNEL_JOB_DENIED, reason}`.
  Unknown kinds, unknown top-level keys, forbidden command fields (`cmd`, `argv`,
  `command`, `env`, `shell`), malformed `task_id`/`commit`, and roles outside the
  job's `allowed_roles` are all denied. Atoms are created only from the fixed
  registry below, never from request input.

### Funções públicas

#### `Workshop.Channel.Registry.kinds/0`

```elixir
def kinds
```

Implementação: [`registry.ex:56`](../../../projects/orchestrator/lib/workshop/channel/registry.ex#L56).

```elixir
@spec kinds() :: %{String.t() => job()}
```

#### `Workshop.Channel.Registry.error_codes/0`

```elixir
def error_codes
```

Implementação: [`registry.ex:59`](../../../projects/orchestrator/lib/workshop/channel/registry.ex#L59).

```elixir
@spec error_codes() :: [String.t()]
```

#### `Workshop.Channel.Registry.authorize/2`

```elixir
def authorize(kind, role)
```

Implementação: [`registry.ex:62`](../../../projects/orchestrator/lib/workshop/channel/registry.ex#L62).

```elixir
@spec authorize(String.t(), atom() | String.t()) :: :ok | {:error, :CHANNEL_JOB_DENIED}
```

#### `Workshop.Channel.Registry.validate/1`

```elixir
def validate(request) when is_map(request)
```

Implementação: [`registry.ex:73`](../../../projects/orchestrator/lib/workshop/channel/registry.ex#L73).

```elixir
@spec validate(term()) :: {:ok, request()} | {:error, :CHANNEL_JOB_DENIED, String.t()}
```

## `Workshop.Channel.Token`

Fonte: [`../../../projects/orchestrator/lib/workshop/channel/token.ex`](../../../projects/orchestrator/lib/workshop/channel/token.ex).

Per-dispatch single-use channel token: mint, then consume atomically.

  A token is 32 random bytes (hex). It is never used as a filename: each token
  has one JSON file named by `sha256(token)` under the channel token dir, holding
  its claims, expiry and `used_at_ms`. Consuming renames that file to
  `<hash>.used`, so a concurrent replay loses the rename and is denied.

### Funções públicas

#### `Workshop.Channel.Token.mint/2`

```elixir
def mint(claims, opts \\ [])
```

Implementação: [`token.ex:25`](../../../projects/orchestrator/lib/workshop/channel/token.ex#L25).

```elixir
@spec mint(claims(), keyword()) :: {:ok, String.t()} | {:error, atom()}
```

#### `Workshop.Channel.Token.consume/3`

```elixir
def consume(token, request_claims, opts \\ [])
```

Implementação: [`token.ex:46`](../../../projects/orchestrator/lib/workshop/channel/token.ex#L46).

```elixir
@spec consume(String.t(), request_claims(), keyword()) :: :ok | {:error, atom()}
```

## `Workshop.Channel.TrustedTree`

Fonte: [`../../../projects/orchestrator/lib/workshop/channel/trusted_tree.ex`](../../../projects/orchestrator/lib/workshop/channel/trusted_tree.ex).

Pins and re-checks the trusted tree the channel host executes from (SPEC-H67 AC-2).

### Funções públicas

#### `Workshop.Channel.TrustedTree.pin/2`

```elixir
def pin(repo, opts \\ [])
```

Implementação: [`trusted_tree.ex:9`](../../../projects/orchestrator/lib/workshop/channel/trusted_tree.ex#L9).

#### `Workshop.Channel.TrustedTree.trusted?/3`

```elixir
def trusted?(pin, worktree, opts \\ [])
```

Implementação: [`trusted_tree.ex:31`](../../../projects/orchestrator/lib/workshop/channel/trusted_tree.ex#L31).

## `Workshop.Channel.Worktree`

Fonte: [`../../../projects/orchestrator/lib/workshop/channel/worktree.ex`](../../../projects/orchestrator/lib/workshop/channel/worktree.ex).

Lists and resolves the registered worktree a channel job may run in (SPEC-H67 AC-3).

### Funções públicas

#### `Workshop.Channel.Worktree.list/1`

```elixir
def list(repo)
```

Implementação: [`worktree.ex:9`](../../../projects/orchestrator/lib/workshop/channel/worktree.ex#L9).

#### `Workshop.Channel.Worktree.resolve/3`

```elixir
def resolve(repo, task_id, _opts \\ [])
```

Implementação: [`worktree.ex:16`](../../../projects/orchestrator/lib/workshop/channel/worktree.ex#L16).

#### `Workshop.Channel.Worktree.resolve_safe/3`

```elixir
def resolve_safe(repo, task_id, opts \\ [])
```

Implementação: [`worktree.ex:26`](../../../projects/orchestrator/lib/workshop/channel/worktree.ex#L26).

#### `Workshop.Channel.Worktree.safe_path?/3`

```elixir
def safe_path?(path, repo_worktree_root, opts \\ [])
```

Implementação: [`worktree.ex:37`](../../../projects/orchestrator/lib/workshop/channel/worktree.ex#L37).

