---
type: Reference
id: REF-WORKSHOP-HARNESS
title: "Workshop harness — referência"
description: "Funções públicas, uso e notas de implementação do slice `harness`."
rag_index: false
tags: [reference, workshop, harness]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `harness` — referência

Integração com hkit por Port: receipt de verify e fast_check explícito.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## `Workshop.Harness.FastCheck`

Fonte: [`../../../projects/orchestrator/lib/workshop/harness/fast_check.ex`](../../../projects/orchestrator/lib/workshop/harness/fast_check.ex).

Explicit-trigger fast-check capability (harness.fast_check v1).
  Runs tiered checks by file type, stops at first failing tier.
  Returns compact diagnostics (file, line, message; at most 20).
  Emits `edit.applied` and `signal.emitted` events for time_to_first_signal_p95.
  Result labelled `evidence: false` (never satisfies an AC per SPEC-H66 §3.2).

### Funções públicas

#### `Workshop.Harness.FastCheck.tier_for/1`

```elixir
def tier_for(path)
```

Implementação: [`fast_check.ex:22`](../../../projects/orchestrator/lib/workshop/harness/fast_check.ex#L22).

#### `Workshop.Harness.FastCheck.tiers_for/1`

```elixir
def tiers_for(paths)
```

Implementação: [`fast_check.ex:34`](../../../projects/orchestrator/lib/workshop/harness/fast_check.ex#L34).

#### `Workshop.Harness.FastCheck.run_tier/3`

```elixir
def run_tier(:elixir, _files, ctx)
```

Implementação: [`fast_check.ex:44`](../../../projects/orchestrator/lib/workshop/harness/fast_check.ex#L44).

#### `Workshop.Harness.FastCheck.run/2`

```elixir
def run(files, ctx)
```

Implementação: [`fast_check.ex:262`](../../../projects/orchestrator/lib/workshop/harness/fast_check.ex#L262).

```elixir
@spec run([String.t()], map()) :: result() | {:error, {:invalid_args, String.t()}}
```

## `Workshop.Harness.Hkit`

Fonte: [`../../../projects/orchestrator/lib/workshop/harness/hkit.ex`](../../../projects/orchestrator/lib/workshop/harness/hkit.ex).

Runs the `hkit` CLI via MuonTrap with process-group kill on timeout.

  The fixed capability `harness.verify` v1 executes:
    `hkit verify --format json --diff --ratchet --layer all --repo <worktree>`

  Real hkit contract:
    - stdout PASS: {"receipt_hash":"blake3:<12hex>","verdict":"PASS"}
    - stdout FAIL: {"verdict":"FAIL","receipt_hash":"blake3:<12hex>","log":".storage/receipts/last-fail.log","essential":"...","hint":...,"code":"..."}
    - .storage/receipts/latest.json contains full receipt with keys:
      receipt_id, git_sha, working_tree_hash ("blake3:<64hex>"), receipt_hash ("blake3:<64hex>"),
      verdict, tests_run, tests_passed, tests_failed, stacks_checked, layers_checked,
      ratchet_status, timestamp_utc, epoch_secs, command, summary, features_profile

  Validation (PASS only):
    - receipt.verdict == stdout verdict
    - receipt.receipt_hash starts with stdout receipt_hash
    - receipt.git_sha == `git rev-parse HEAD` in worktree
    - receipt.epoch_secs >= run start time (stale receipt rejection)
    - tests_run > 0 when verdict == "PASS" (fail-closed: 0 tests executed = HARNESS_FAILED)

  Returns: %{verdict, receipt_hash, working_tree_hash, git_sha, tests_run, log, summary}

### Funções públicas

#### `Workshop.Harness.Hkit.run/3`

```elixir
def run(worktree, opts \\ [], ctx \\ %{})
```

Implementação: [`hkit.ex:54`](../../../projects/orchestrator/lib/workshop/harness/hkit.ex#L54).

```elixir
@spec run( String.t(), keyword(), map() ) :: run_result()
```

