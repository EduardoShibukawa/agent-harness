---
type: Spec
id: SPEC-R2
title: "Rename Orchestrator/Workshop to Baixo"
description: "Renames the Elixir orchestrator/runtime (projects/orchestrator, app :workshop, Workshop.*) to apps/baixo, Baixo.*, mix baixo.*. The bass holds the harmony and the tempo, like OTP supervision."
rag_index: false
tags: [spec, rename, baixo, elixir, workshop, barulho-universe]
related:
  - docs/INTENT-V2.md
  - docs/vision/workshop-revamp.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/apps/agent/specs/SPEC-H73-minimal-agent-product.md # R1 cavaco (in progress, reference only; do not write R1)
  - docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md
  - docs/apps/hkit/specs/SPEC-R3-rename-hkit-to-barulho.md
  - docs/apps/hkit/specs/SPEC-R5-clave-secrets-vault.md
updated: 2026-12-22T00:00:00Z
horizon: V2
adrs: [ADR-H08, ADR-H09]
status: draft
delivery: draft
acs:
  AC-1: "projects/orchestrator moved to apps/baixo with Mix app :baixo and module prefix Baixo; mix baixo.* works; mise run baixo:check passes."
  AC-2: "All internal refs updated: Workshop.* -> Baixo.*, :workshop -> :baixo, workshop_* -> baixo_*, config keys, SQLite DB/tables, socket."
  AC-3: "hkit bridge extension updated to call baixo CLI/JSON; TRACEPARENT propagation unchanged; fallback when baixo absent."
  AC-4: "Compatibility alias period: mix workshop.* kept as thin wrappers calling mix baixo.* for >=1 milestone; deprecation warnings emitted."
  AC-5: "Grep-based AC: no stale 'workshop'/'orchestrator' refs outside docs/reports/ and alias wrappers; 'baixo' appears in all expected places."
  AC-6: "REAL verification: mix baixo.demo runs; mix workshop.demo (alias) runs; hkit verify --diff --ratchet --layer all --repo . passes."
---

# SPEC-R2 — Rename Orchestrator/Workshop to Baixo

> **Status:** draft. R1 (cavaco) is tracked in SPEC-H73 (`docs/apps/agent/specs/SPEC-H73-minimal-agent-product.md`) and is in progress by another worker; this spec references R1 as a dependency and does not write it.

## 1. Context

- **Baixo** (bass) = the Elixir orchestrator/runtime: holds harmony and tempo, like OTP supervision.
- Current: `projects/orchestrator/`, Mix app `:workshop`, `Workshop.*`. Target: `apps/baixo/`, `:baixo`, `Baixo.*`, `mix baixo.*`.
- Depends on R1 (cavaco) and R5 phase 1 (Cavaco.Secrets resolver + hkit gate, secrets for dogfood). GitHub repo rename is an owner action (not planned here).

## 2. Scope (all references)

| Area | From | To |
|------|------|----|
| Folder / app | `projects/orchestrator/`, `:workshop` | `apps/baixo/`, `:baixo` |
| Modules / tasks | `Workshop.*`, `mix workshop.*` | `Baixo.*`, `mix baixo.*` |
| Config / env | `workshop`, `WORKSHOP_*` | `baixo`, `BAIXO_*` (`WORKSHOP_*` alias 1 milestone) |
| State | `workshop.db`/`workshop_events` | `baixo.db`/`baixo_events` |
| Socket / mise / harness | `workshop.sock`, `workshop:*`, `.harness/workshop/` | `baixo.sock`, `baixo:*`, `.harness/baixo/` |

Out of scope: R1/R3/R4/R5 implementation, GitHub repo rename.

## 3. Key Changes

- **Structure:** `apps/baixo/mix.exs` (`app: :baixo`, `mod: {Baixo.Application, []}`), `lib/baixo/*.ex`, `lib/baixo/{channel,eval,extensions,intent,sandbox,state,tools}/`, mirrored tests.
- **Modules (representative):** `Workshop.{Application,Channel.{Broker,Server},Eval.{Runner,Recorder},Extensions,Intent,Sandbox,State.{EventLog,Schema},Tools,Agent,Risk}` -> `Baixo.*` same shape.
- **Config:** `config/runtime.exs` keys `baixo`; Unix socket `~/.baixo/baixo.sock` (`0600`); `.harness/baixo/config.yaml`.
- **Mise:** `baixo:{deps,format,compile,test,check}` (`dir: apps/baixo`); `workshop:*` thin wrappers that warn + delegate.
- **Adapters/bridge:** `adapters/{opencode_plugin,pi_extension,agent_shim}.ts` refs `workshop` -> `baixo`; `Baixo.Extensions.HkitBridge` calls baixo CLI/JSON, passes `TRACEPARENT`.
- **Docs/skills:** `docs/apps/workshop/` -> `docs/apps/baixo/` (actual move during R2 impl; this spec is placed under `docs/apps/workshop/specs/` as a deliberate transition location until the move). Update `docs/INDEX.md`, `VISION_AND_MVP.md`, vision, README; skill refs `mix workshop.*`/`Workshop.*` -> `mix baixo.*`/`Baixo.*`.

## 4. Compatibility & Verification

- **Alias (>=1 milestone):** `mix workshop.*` wrappers + `WORKSHOP_*` env aliases; deprecation warnings.
- **Grep AC:**
  ```bash
  grep -rIlE "workshop|orchestrator" --exclude-dir={target,_build,deps,node_modules,.git,.storage} . \
    | grep -v "docs/reports/\|SPEC-R2\|alias" | wc -l  # expected 0 after rename
  ```
- **REAL verification (after implementation):**
  ```bash
  cargo build -p hkit-cli
  cd apps/baixo && mix deps.get && mix compile --warnings-as-errors && mix test
  mix baixo.demo && mix workshop.demo   # alias works
  ./target/debug/hkit verify --diff --ratchet --layer all --repo .
  ```

## 5. Dependencies / Tasks

Order (per VISION_AND_MVP): R1 cavaco -> R5 phase 1 (Cavaco.Secrets MVP) -> **R2 baixo** -> R3 barulho -> R5 phase 2 (clave CLI/vault) -> R4 afina. R2 depends on R1 and R5 phase 1.
Tasks (impl phase): T01 move folder+mix, T02 module renames, T03 config/db/socket/env, T04 mise+aliases, T05 adapters/bridge, T06 docs/skills, T07 real verification.
