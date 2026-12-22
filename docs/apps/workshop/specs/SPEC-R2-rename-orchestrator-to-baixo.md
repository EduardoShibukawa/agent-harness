---
type: Spec
id: SPEC-R2
title: Rename Orchestrator to Baixo
description: Rename the Elixir orchestrator/runtime from `projects/orchestrator` (app `:workshop`, `Workshop.*`, `mix workshop.*`) to `apps/baixo` (app `:baixo`, `Baixo.*`, `mix baixo.*`). The bass holds the harmony and the tempo, like OTP supervision.
rag_index: false
tags: [spec, rename, baixo, orchestrator, elixir, barulho-universe]
related:
  - VISION_AND_MVP.md
  - docs/apps/hkit/specs/SPEC-R3-rename-hkit-to-barulho.md
  - docs/apps/hkit/specs/SPEC-R4-afina-subcommand.md
  - docs/apps/hkit/specs/SPEC-R5-clave-secrets-vault.md
  - docs/vision/workshop-revamp.md
  - docs/INDEX.md
  - projects/orchestrator/mix.exs
  - projects/orchestrator/lib/workshop/
updated: 2026-12-22T00:00:00Z
---

# SPEC-R2 — Rename Orchestrator to Baixo

> **Stage:** `R2` of Barulho Universe rename sequence (after SPEC-R1 `cavaco`, before SPEC-R3 `barulho`)  
> **Scope:** Documentation and rename specification only. No code changes in this spec.  
> **Depends on:** SPEC-R1 (cavaco) for the minimal agent foundation; SPEC-R5 (clave MVP) for secrets needed by the orchestrator runtime.

---

## 1. Problem & Motivation

The project is being renamed into the "Barulho" universe (Brazilian bar-music metaphor). The Elixir orchestrator/runtime currently lives at:
- **Path:** `projects/orchestrator/`
- **Mix app:** `:workshop`
- **Module namespace:** `Workshop.*`
- **CLI tasks:** `mix workshop.*`

This must become:
- **Path:** `apps/baixo/`
- **Mix app:** `:baixo`
- **Module namespace:** `Baixo.*`
- **CLI tasks:** `mix baixo.*`

The name "baixo" (bass) reflects its role: it holds the harmony and the tempo, like OTP supervision.

---

## 2. Design Goals & Hard Non-Goals

### Goals
- Document the complete rename surface for the Elixir orchestrator.
- Define compatibility alias period: `mix workshop.*` tasks remain functional (delegating to `mix baixo.*` with a deprecation warning) for at least one milestone.
- Specify grep-based acceptance criterion: **no stale `workshop`/`Workshop`/`orchestrator` references outside `docs/reports/`** after migration.
- Specify real verification AC: `mix baixo.demo` (or equivalent smoke task) runs successfully; `mix workshop.demo` still works during alias period.

### Non-Goals (Hard Constraints)
- **No code changes** in this spec — implementation is a separate execution slice.
- **No GitHub repo rename** — owner action only.
- **No changes to `hkit`/Rust crates** — covered by SPEC-R3.
- **No changes to `data-ml`** — stays `data-ml` (package rename optional, low priority).
- **No SPEC-R1 (cavaco) work** — separate worker, only referenced here.

---

## 3. Rename Surface (All References to Update)

### 3.1. File System & Project Structure
| Current | Target |
|---------|--------|
| `projects/orchestrator/` | `apps/baixo/` |
| `projects/orchestrator/mix.exs` | `apps/baixo/mix.exs` |
| `projects/orchestrator/lib/workshop/` | `apps/baixo/lib/baixo/` |
| `projects/orchestrator/test/workshop/` | `apps/baixo/test/baixo/` |

### 3.2. Mix Configuration (`mix.exs`)
```elixir
# Current
def project do
  [app: :workshop, version: "0.1.0", ...]
end

def application do
  [mod: {Workshop.Application, []}, ...]
end

# Target
def project do
  [app: :baixo, version: "0.1.0", ...]
end

def application do
  [mod: {Baixo.Application, []}, ...]
end
```

### 3.3. Module Namespace (`Workshop.*` → `Baixo.*`)
All modules under `lib/workshop/` and `test/workshop/` must be renamed:
- `Workshop.Application` → `Baixo.Application`
- `Workshop.Agent.*` → `Baixo.Agent.*`
- `Workshop.Channel.*` → `Baixo.Channel.*`
- `Workshop.State.*` → `Baixo.State.*`
- `Workshop.Tasks.*` → `Baixo.Tasks.*`
- `Workshop.Trace.*` → `Baixo.Trace.*`
- `Workshop.Metrics.*` → `Baixo.Metrics.*`
- `Workshop.Capabilities.*` → `Baixo.Capabilities.*`
- `Workshop.Merge.*` → `Baixo.Merge.*`
- `Workshop.Verify.*` → `Baixo.Verify.*`
- `Workshop.Setup.*` → `Baixo.Setup.*`
- `Workshop.Roles.*` → `Baixo.Roles.*`
- `Workshop.Goal` → `Baixo.Goal`
- `Workshop.Risk` → `Baixo.Risk`

### 3.4. Mix Tasks (`mix workshop.*` → `mix baixo.*`)
All `mix workshop.*` task modules must be renamed and aliased:
- `Mix.Tasks.Workshop.*` → `Mix.Tasks.Baixo.*`
- During alias period: `Mix.Tasks.Workshop.*` modules remain but delegate to `Mix.Tasks.Baixo.*` with a deprecation warning printed to stderr.

### 3.5. Configuration & Documentation References
| Category | Files/Patterns to Update |
|----------|--------------------------|
| Docs | `docs/INDEX.md`, `docs/vision/workshop-revamp.md`, `VISION_AND_MVP.md`, `docs/architecture/ARQ-H04-workshop-interfaces-and-server.md`, `docs/architecture/ARQ-H08-elixir-workshop-runtime.md`, `docs/specs/SPEC-H61-orchestrator-adlc.md`, `docs/specs/SPEC-H62-workshop-runtime-and-tooling.md` |
| README | `projects/orchestrator/README.md` → `apps/baixo/README.md` |
| AGENTS.md | `projects/orchestrator/AGENTS.md` → `apps/baixo/AGENTS.md` |
| Skills | Any skill referencing `workshop` or `Workshop` |
| Adapters | Any adapter referencing the orchestrator path |
| Scripts/CI | `mise.toml`, `.github/workflows/`, any shell scripts calling `mix workshop.*` |
| Schemas | Any schema referencing `workshop` in examples or descriptions |

### 3.6. External References (Orca, Pi, OpenCode)
- Orca worktree configs referencing `projects/orchestrator`
- Agent shims and hooks calling `mix workshop.*`
- Any `HKIT_*` or `BARULHO_*` env vars specific to the orchestrator

---

## 4. Compatibility Alias Period

- **Duration:** At least one milestone (per VISION_AND_MVP.md milestones: MVP → V1 → V2/Vn).
- **Mechanism:** Keep `Mix.Tasks.Workshop.*` modules that delegate to `Mix.Tasks.Baixo.*` and print a deprecation warning:
  ```elixir
  defmodule Mix.Tasks.Workshop.Demo do
    @moduledoc false
    def run(_args) do
      IO.puts("WARNING: 'mix workshop.demo' is deprecated; use 'mix baixo.demo'")
      Mix.Tasks.Baixo.Demo.run([])
    end
  end
  ```
- **Removal:** After the alias period, `Mix.Tasks.Workshop.*` modules are deleted.

---

## 5. Acceptance Criteria

### 5.1. Grep-Based AC (Documentation/Spec Level)
```
grep -rIl "workshop\|Workshop\|orchestrator" --exclude-dir={target,_build,deps,node_modules,.git,.storage,docs/reports} . | wc -l
```
**Must return 0** after migration (except `docs/reports/` which are historical archives).

### 5.2. Real Verification AC (Implementation Level)
- `mix baixo.demo` (or equivalent smoke task) runs successfully and exits 0.
- `mix workshop.demo` runs successfully during alias period (delegates to `baixo` with warning).
- `mix test` in `apps/baixo/` passes with 0 failures.
- `mix format --check-formatted` passes.
- `mix compile --warnings-as-errors` passes.

---

## 6. Dependencies & Ordering

| Spec | Name | Dependency |
|------|------|------------|
| SPEC-R1 | Cavaco (minimal agent) | **Before R2** — orchestrator uses cavaco as agent foundation |
| SPEC-R5 | Clave (secrets vault MVP) | **Before R2** — orchestrator needs runtime secret injection |
| SPEC-R2 | Baixo (this spec) | After R1, R5 |
| SPEC-R3 | Barulho (Rust core/CLI) | After R2 |
| SPEC-R4 | Afina (adaptive harness) | After R3 |

**Suggested program order:** R1 → R5 → R2 → R3 → R4

---

## 7. Open Questions (for Owner Decision)

1. **Path depth:** `apps/baixo/` vs `apps/orchestrator/baixo/`? Task says `apps/baixo/`.
2. **Mix task alias naming:** Keep exact task names (`demo`, `run`, `eval`) or prefix? Task implies exact names (`mix baixo.*`).
3. **Version bump:** Does `:baixo` start at `0.1.0` or inherit `:workshop` version?
4. **Hex publishing:** If `:workshop` was published, handle name transfer on Hex.pm (owner action).

---

## 8. Related Specs & Documents

- **SPEC-R1** (cavaco): Minimal extensible Elixir agent (separate worker, in progress)
- **SPEC-R3**: Rename `hkit` → `barulho` (Rust core/CLI)
- **SPEC-R4**: `barulho afina` subcommand (bootstrap + evolution)
- **SPEC-R5**: `clave` secrets vault (MVP: import from `~/.pi/agent/auth.json`, `opencode` auth)
- **VISION_AND_MVP.md**: Program milestones, updated with priority order
- **docs/vision/workshop-revamp.md**: "Naming: the Barulho universe" paragraph
- **docs/INDEX.md**: Spec index rows added
