---
type: Reference
id: REF-WORKSHOP-SANDBOX
title: "Workshop sandbox — referência"
description: "Funções públicas, uso e notas de implementação do slice `sandbox`."
rag_index: false
tags: [reference, workshop, sandbox]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `sandbox` — referência

Executor sandbox em processo separado, perfil OS, cliente/servidor e política de scripts.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## `Workshop.Sandbox.Host`

Fonte: [`../../../projects/orchestrator/lib/workshop/sandbox/host.ex`](../../../projects/orchestrator/lib/workshop/sandbox/host.ex).

Host side of the code-mode sandbox.

  Validates script via `ScriptPolicy`, launches runner via RunnerClient with timeout,
  handles JSON-lines capability requests (read-scope only), returns compact result.

### Funções públicas

#### `Workshop.Sandbox.Host.run_script/3`

```elixir
def run_script(script_source, ctx, opts \\ [])
```

Implementação: [`host.ex:25`](../../../projects/orchestrator/lib/workshop/sandbox/host.ex#L25).

```elixir
@spec run_script(String.t(), ctx(), keyword()) :: {:ok, term()} | {:error, String.t()}
```

#### `Workshop.Sandbox.Host.handle_request/2`

```elixir
def handle_request(request, ctx)
```

Implementação: [`host.ex:63`](../../../projects/orchestrator/lib/workshop/sandbox/host.ex#L63).

```elixir
@spec handle_request(map(), ctx()) :: {:ok, Envelope.response()} | {:error, String.t()}
```

## `Workshop.Sandbox.OsProfile`

Fonte: [`../../../projects/orchestrator/lib/workshop/sandbox/os_profile.ex`](../../../projects/orchestrator/lib/workshop/sandbox/os_profile.ex).

Selects and describes the OS sandbox for the code-mode runner.

  macOS: Seatbelt (`sandbox-exec`) applies a deny-default profile. It blocks reads
  outside the allowlisted paths (the real `~/.ssh` is unreadable), writes outside the
  per-run tmp dir, and all network access. It has no memory cgroups; `ulimit -v`/`-t`
  in the launcher are the only resource limits. Linux: bubblewrap with `--unshare-net`,
  read-only binds and a tmpfs `/tmp`. Agent shells are themselves sandboxed: nested
  deny-default profiles abort (134) or fail with `sandbox_apply: Operation not permitted`,
  while permissive probes can still succeed, so `seatbelt_usable?/0` probes with a
  deny-default profile. The owner/verifier runs the denial tests in a non-nested shell
  (Orca terminal or plain terminal) for real denials; agent shells prove fail-closed
  (SANDBOX_DENIED, never an unsandboxed run).
  `launcher: :direct` exists only in the test build (compile-time) for protocol tests;
  production always uses the OS sandbox.

### Funções públicas

#### `Workshop.Sandbox.OsProfile.os/0`

```elixir
def os
```

Implementação: [`os_profile.ex:24`](../../../projects/orchestrator/lib/workshop/sandbox/os_profile.ex#L24).

```elixir
@spec os() :: :macos | :linux | atom()
```

#### `Workshop.Sandbox.OsProfile.binary/1`

```elixir
def binary(opts)
```

Implementação: [`os_profile.ex:33`](../../../projects/orchestrator/lib/workshop/sandbox/os_profile.ex#L33).

```elixir
@spec binary(keyword()) :: String.t()
```

#### `Workshop.Sandbox.OsProfile.available?/1`

```elixir
def available?(binary)
```

Implementação: [`os_profile.ex:49`](../../../projects/orchestrator/lib/workshop/sandbox/os_profile.ex#L49).

```elixir
@spec available?(String.t()) :: boolean()
```

#### `Workshop.Sandbox.OsProfile.profile_path/0`

```elixir
def profile_path
```

Implementação: [`os_profile.ex:52`](../../../projects/orchestrator/lib/workshop/sandbox/os_profile.ex#L52).

```elixir
@spec profile_path() :: String.t()
```

#### `Workshop.Sandbox.OsProfile.seatbelt_usable?/0`

```elixir
def seatbelt_usable?
```

Implementação: [`os_profile.ex:55`](../../../projects/orchestrator/lib/workshop/sandbox/os_profile.ex#L55).

```elixir
@spec seatbelt_usable?() :: boolean()
```

#### `Workshop.Sandbox.OsProfile.runner_env/3`

```elixir
def runner_env(run_tmp, script_path, extra_bins \\ nil)
```

Implementação: [`os_profile.ex:69`](../../../projects/orchestrator/lib/workshop/sandbox/os_profile.ex#L69).

```elixir
@spec runner_env(String.t(), String.t(), [String.t()] | String.t() | nil) :: [ {String.t(), String.t()} ]
```

#### `Workshop.Sandbox.OsProfile.sandbox_command/6`

```elixir
def sandbox_command(opts, worktree, run_tmp, elixir_root, erl_root, app_root)
```

Implementação: [`os_profile.ex:90`](../../../projects/orchestrator/lib/workshop/sandbox/os_profile.ex#L90).

```elixir
@spec sandbox_command(keyword(), String.t(), String.t(), String.t(), String.t(), String.t()) :: [ String.t() ] | nil
```

## `Workshop.Sandbox.RunnerClient`

Fonte: [`../../../projects/orchestrator/lib/workshop/sandbox/runner_client.ex`](../../../projects/orchestrator/lib/workshop/sandbox/runner_client.ex).

Manages a runner process with bidirectional JSON-lines communication over stdio.
  A shell wrapper scrubs the environment, applies rlimits and execs under the OS sandbox;
  it never falls back to an unsandboxed runner.
  BEAM port children lead their own process group (erl_child_setup), so -pid targets only the runner.

### Funções públicas

#### `Workshop.Sandbox.RunnerClient.start_link/3`

```elixir
def start_link(script_source, ctx, opts \\ [])
```

Implementação: [`runner_client.ex:35`](../../../projects/orchestrator/lib/workshop/sandbox/runner_client.ex#L35).

```elixir
@spec start_link(String.t(), map(), keyword()) :: GenServer.on_start()
```

#### `Workshop.Sandbox.RunnerClient.run/3`

```elixir
def run(script_source, ctx, opts \\ [])
```

Implementação: [`runner_client.ex:40`](../../../projects/orchestrator/lib/workshop/sandbox/runner_client.ex#L40).

```elixir
@spec run(String.t(), map(), keyword()) :: {:ok, term()} | {:error, String.t()}
```

### Callbacks e funções internas

- [`init`](../../../projects/orchestrator/lib/workshop/sandbox/runner_client.ex#L54) — `def init({script_source, ctx, opts})`
- [`handle_call`](../../../projects/orchestrator/lib/workshop/sandbox/runner_client.ex#L193) — `def handle_call(:run, from, state)`
- [`handle_info`](../../../projects/orchestrator/lib/workshop/sandbox/runner_client.ex#L205) — `def handle_info({_port, {:data, {:eol, line}}}, state)`

## `Workshop.Sandbox.RunnerMain`

Fonte: [`../../../projects/orchestrator/lib/workshop/sandbox/runner_main.ex`](../../../projects/orchestrator/lib/workshop/sandbox/runner_main.ex).

Entry point for the isolated runner process.

  Reads script from `RUNNER_SCRIPT_PATH` env var, evaluates it with an injected
  `cap/2` function that speaks JSON-lines over stdio (stdout=request, stdin=reply).
  Never returns to caller; exits on script completion or error.

### Funções públicas

#### `Workshop.Sandbox.RunnerMain.main/0`

```elixir
def main
```

Implementação: [`runner_main.ex:11`](../../../projects/orchestrator/lib/workshop/sandbox/runner_main.ex#L11).

```elixir
@spec main() :: no_return()
```

#### `Workshop.Sandbox.RunnerMain.cap/2`

```elixir
def cap(name, args)
```

Implementação: [`runner_main.ex:83`](../../../projects/orchestrator/lib/workshop/sandbox/runner_main.ex#L83).

```elixir
@spec cap(String.t(), map()) :: term()
```

## `Workshop.Sandbox.ScriptPolicy`

Fonte: [`../../../projects/orchestrator/lib/workshop/sandbox/script_policy.ex`](../../../projects/orchestrator/lib/workshop/sandbox/script_policy.ex).

Static analysis of code-mode scripts. Pure, no side effects.

  Allowed: literals, `=`, pipes, `Enum`/`Map`/`String`/`List`/`Kernel` calls, `cap/2`.
  Rejected: `File`, `System`, `Port`, `:os`, `Code`, `spawn`, `send`, `receive`,
  `apply`, module attributes, `:erlang.*`, dynamic atom creation.

### Funções públicas

#### `Workshop.Sandbox.ScriptPolicy.validate/1`

```elixir
def validate(source)
```

Implementação: [`script_policy.ex:87`](../../../projects/orchestrator/lib/workshop/sandbox/script_policy.ex#L87).

```elixir
@spec validate(String.t()) :: {:ok, Macro.t()} | {:error, String.t()}
```

