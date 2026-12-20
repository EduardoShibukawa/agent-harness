---
type: Reference
id: REF-WORKSHOP-VERIFY
title: "Workshop verify — referência"
description: "Funções públicas, uso e notas de implementação do slice `verify`."
rag_index: false
tags: [reference, workshop, verify]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `verify` — referência

Verificação independente de AC, checagem de docs e gate fail-closed de Definition of Done.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## Uso e implementação

```elixir
Workshop.Verify.DodGate.check(evidence)
# {:ok, %{verdict: "PASS"}} ou {:error, [:ac_missing, :receipt_stale, ...]}

Workshop.Verify.DocsCheck.check(changed_files, index_content, existing_paths)
Workshop.Verify.AcVerifier.verify(...)     # receipt ligado ao tree_hash atual
```

Implementação:

- `DodGate.check/1` é pura e fail-closed: chave ausente ou malformada falha; nunca levanta
  exceção. Motivos: `:ac_missing`, `:ac_failed`, `:receipt_missing`, `:receipt_invalid`,
  `:receipt_stale`, `:tests_skipped`, `:docs_missing`, `:trace_missing`, `:review_missing`,
  `:approval_missing`, `:open_escalation`.
- `DocsCheck` só lê os arquivos alterados e `docs/INDEX.md`. Regras: `HG-DOCS-FRONTMATTER`,
  `HG-DOCS-INDEX`, `HG-DOCS-DANGLING`, `HG-DOCS-STALE`. `docs_only?/1` decide o tier de risco.
- `AcVerifier` recalcula o `tree_hash` (blake3) e recusa receipt de outra árvore
  (`:tree_hash_mismatch`).

## `Workshop.Verify.AcVerifier`

Fonte: [`../../../projects/orchestrator/lib/workshop/verify/ac_verifier.ex`](../../../projects/orchestrator/lib/workshop/verify/ac_verifier.ex).

Independent AC recipe verifier with tree-bound receipts.

### Funções públicas

#### `Workshop.Verify.AcVerifier.verify/4`

```elixir
def verify(task, worktree, verifier, opts \\ [])
```

Implementação: [`ac_verifier.ex:48`](../../../projects/orchestrator/lib/workshop/verify/ac_verifier.ex#L48).

```elixir
@spec verify(task(), String.t(), String.t(), keyword()) :: {:ok, result()} | {:error, :same_actor | :tree_hash_error | :recipe_not_allowlisted | :ac_errors | :tree_hash_mismatch | :hkit_fail | term}
```

#### `Workshop.Verify.AcVerifier.working_tree_hash/1`

```elixir
def working_tree_hash(w)
```

Implementação: [`ac_verifier.ex:76`](../../../projects/orchestrator/lib/workshop/verify/ac_verifier.ex#L76).

```elixir
@spec working_tree_hash(String.t()) :: {:ok, String.t()} | {:error, :tree_hash_error, String.t()} # Compute working tree hash including unstaged changes via temporary index # Respects .gitignore: stages tracked file changes with 'add -u', adds untracked non-ignored files
```

## `Workshop.Verify.DocsCheck`

Fonte: [`../../../projects/orchestrator/lib/workshop/verify/docs_check.ex`](../../../projects/orchestrator/lib/workshop/verify/docs_check.ex).

Pure documentation checks for the ADLC docs role (SPEC-H65 §4, AC-6).

  `check/3` reads only the changed files, `docs/INDEX.md` and the existing repo paths, and
  returns `{:ok, %{docs_only: boolean}}` or `{:error, [%{rule, path, message}]}` for the
  frontmatter, INDEX-row, dangling-link and unnamed `STALE` marker rules. No I/O and no Tucupi
  extractor/graph/drift (AC-7); `docs_only?/1` matches the low-risk docs tier.

### Funções públicas

#### `Workshop.Verify.DocsCheck.check/3`

```elixir
def check(files, index_content, existing_paths) when is_list(files) and is_binary(index_content)
```

Implementação: [`docs_check.ex:22`](../../../projects/orchestrator/lib/workshop/verify/docs_check.ex#L22).

```elixir
@spec check([file()], String.t(), MapSet.t() | [String.t()]) :: {:ok, %{docs_only: boolean()}} | {:error, [finding()]}
```

#### `Workshop.Verify.DocsCheck.docs_only?/1`

```elixir
def docs_only?(files)
```

Implementação: [`docs_check.ex:34`](../../../projects/orchestrator/lib/workshop/verify/docs_check.ex#L34).

```elixir
@spec docs_only?([file()]) :: boolean()
```

## `Workshop.Verify.DodGate`

Fonte: [`../../../projects/orchestrator/lib/workshop/verify/dod_gate.ex`](../../../projects/orchestrator/lib/workshop/verify/dod_gate.ex).

Fail-closed Definition of Done checklist (SPEC-H66 §5).

  `check/1` is pure over one evidence map: `{:ok, %{verdict: "PASS"}}` only when every item
  passes, else `{:error, reasons}` with one atom per failed item (`:ac_missing`, `:ac_failed`,
  `:receipt_missing`, `:receipt_invalid`, `:receipt_stale`, `:tests_skipped`, `:docs_missing`,
  `:trace_missing`, `:review_missing`, `:approval_missing`, `:open_escalation`). Missing or
  malformed keys fail closed and never raise.

### Funções públicas

#### `Workshop.Verify.DodGate.check/1`

```elixir
def check(evidence) when is_map(evidence)
```

Implementação: [`dod_gate.ex:15`](../../../projects/orchestrator/lib/workshop/verify/dod_gate.ex#L15).

```elixir
@spec check(map()) :: {:ok, %{verdict: String.t()}} | {:error, [atom()]}
```

