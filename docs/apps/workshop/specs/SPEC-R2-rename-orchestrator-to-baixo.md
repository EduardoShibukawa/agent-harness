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
  - docs/apps/agent/specs/SPEC-H73-minimal-agent-product.md
  - docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md
  - docs/apps/hkit/specs/SPEC-R3-rename-hkit-to-barulho.md
  - docs/apps/hkit/specs/SPEC-R5-clave-secrets-vault.md
updated: 2026-12-22T00:00:00Z
horizon: V2
adrs: [ADR-H08, ADR-H09]
status: draft
acs:
  AC-1: "projects/orchestrator moved to apps/baixo with Mix app name :baixo and module prefix Baixo; mix baixo.* tasks work; mise run baixo:check passes."
  AC-2: "All internal references updated: Workshop.* -> Baixo.*, :workshop -> :baixo, workshop_* -> baixo_*, module paths, config keys, SQLite tables, event log schema."
  AC-3: "hkit bridge extension (optional) updated to call baixo CLI/JSON; TRACEPARENT propagation unchanged; fallback when baixo absent."
  AC-4: "Compatibility alias period: mix workshop.* tasks kept as thin wrappers calling mix baixo.* for at least one milestone; deprecation warnings emitted."
  AC-5: "Grep-based AC: no stale 'workshop' or 'orchestrator' references outside docs/reports/ and the alias wrappers; 'baixo' appears in all expected places."
  AC-6: "REAL verification: mix baixo.demo runs; mix workshop.demo (alias) runs; hkit verify --diff --ratchet --layer all --repo . passes."

---

# SPEC-R2 — Rename Orchestrator/Workshop to Baixo

> **Status:** draft. Reference only; R1 (cavaco) is in progress by another worker.

## 1. Context

- The owner renames the project into the "Barulho" universe (Brazilian bar-music metaphor).
- **baixo** = the Elixir orchestrator/runtime: holds the harmony and the tempo, like OTP supervision.
- Current location: `projects/orchestrator/`, Mix app `:workshop`, module prefix `Workshop.*`.
- Target location: `apps/baixo/`, Mix app `:baixo`, module prefix `Baixo.*`, `mix baixo.*` tasks.
- Depends on R1 (cavaco — the minimal extensible Elixir agent) and R5 (clave — secrets vault for dogfood).
- This spec covers ALL references: code, config, docs, mise tasks, adapters, schemas, installed shims, skills.

## 2. Scope

### In Scope

| Area | From | To |
|------|------|----|
| Folder | `projects/orchestrator/` | `apps/baixo/` |
| Mix app | `:workshop` | `:baixo` |
| Module prefix | `Workshop.` | `Baixo.` |
| Mix tasks | `mix workshop.*` | `mix baixo.*` |
| Config key | `workshop` | `baixo` |
| SQLite DB | `workshop.db` / `workshop_events.db` | `baixo.db` / `baixo_events.db` |
| Event log table | `workshop_events` | `baixo_events` |
| OTP app name | `workshop` | `baixo` |
| Unix socket | `workshop.sock` | `baixo.sock` |
| Mise tasks | `workshop:*` | `baixo:*` |
| Harness config | `.harness/workshop/` | `.harness/baixo/` |
| Skills references | `hkit-orchestrate` etc. | Updated to `baixo` context |

### Out of Scope

- R1 (cavaco) — separate agent app under `projects/agent/` (another worker).
- R3 (barulho) — Rust core/CLI rename.
- R4 (afina) — adaptive harness subcommand.
- R5 (clave) — secrets vault (referenced as dependency).
- GitHub repo rename (owner action).
- Actual implementation — this is a spec only.

## 3. Detailed Changes

### 3.1 Folder Structure & Mix Project

```
apps/baixo/
├── mix.exs                    # app: :baixo, mod: {Baixo.Application, []}
├── lib/
│   ├── baixo.ex               # Baixo (top-level API)
│   ├── baixo/
│   │   ├── application.ex     # Baixo.Application
│   │   ├── channel/           # Baixo.Channel.* (Unix socket server)
│   │   ├── eval/              # Baixo.Eval.*
│   │   ├── extensions/        # Baixo.Extensions.*
│   │   ├── intent/            # Baixo.Intent.*
│   │   ├── sandbox/           # Baixo.Sandbox.*
│   │   ├── state/             # Baixo.State.* (SQLite event log)
│   │   ├── tools/             # Baixo.Tools.*
│   │   └── ...
│   └── baixo_web/             # (future) web UI client
├── test/
│   └── baixo/                 # mirrored structure
├── .harness/baixo/config.yaml # per-app harness config
└── README.md
```

### 3.2 Key Module Renames (representative, not exhaustive)

| Old | New |
|-----|-----|
| `Workshop.Application` | `Baixo.Application` |
| `Workshop.Channel.Broker` | `Baixo.Channel.Broker` |
| `Workshop.Channel.Server` | `Baixo.Channel.Server` |
| `Workshop.Eval.Runner` | `Baixo.Eval.Runner` |
| `Workshop.Eval.Recorder` | `Baixo.Eval.Recorder` |
| `Workshop.Extensions` | `Baixo.Extensions` |
| `Workshop.Intent` | `Baixo.Intent` |
| `Workshop.Sandbox` | `Baixo.Sandbox` |
| `Workshop.State.EventLog` | `Baixo.State.EventLog` |
| `Workshop.State.Schema` | `Baixo.State.Schema` |
| `Workshop.Tools` | `Baixo.Tools` |
| `Workshop.Agent` | `Baixo.Agent` (bridge to `projects/agent`) |
| `Workshop.Risk` | `Baixo.Risk` |

### 3.3 Config & Environment

- `mix.exs`: `app: :baixo`, `mod: {Baixo.Application, []}`, `deps: [{:workshop_agent, path: "../agent"}]`
- `.harness/baixo/config.yaml`: profile, verify rules, packs for Elixir
- `config/runtime.exs` or equivalent: `baixo` prefix for all config keys
- SQLite: `baixo_events.db`, table `baixo_events`, columns unchanged
- Unix socket path: `~/.baixo/baixo.sock` (owner-only, `0600`)
- Env vars: `BAIXO_*` (new), `WORKSHOP_*` kept as deprecated aliases for one milestone

### 3.4 Mise Tasks (mise.toml)

```toml
[tasks."baixo:deps"]
description = "Fetch Elixir dependencies for baixo app"
dir = "apps/baixo"
run = "mix deps.get"

[tasks."baixo:format"]
description = "Check Elixir formatting for baixo app"
dir = "apps/baixo"
run = "mix format --check-formatted"

[tasks."baixo:compile"]
description = "Compile baixo app with warnings as errors"
dir = "apps/baixo"
run = "mix compile --warnings-as-errors"

[tasks."baixo:test"]
description = "Run baixo app tests"
dir = "apps/baixo"
run = "mix test"

[tasks."baixo:check"]
description = "Full baixo app check (deps, format, compile, test)"
dir = "apps/baixo"
depends = ["baixo:deps", "baixo:format", "baixo:compile", "baixo:test"]
```

Old `workshop:*` tasks kept as thin wrappers:
```toml
[tasks."workshop:check"]
description = "DEPRECATED: use baixo:check"
run = "echo 'WARNING: workshop:* tasks deprecated; use baixo:*' && mise run baixo:check"
```

### 3.5 Adapters & Bridges

- `adapters/opencode_plugin.ts`: `hkit` bridge unchanged; optional `baixo` CLI calls updated.
- `adapters/pi_extension.ts`: same.
- `adapters/agent_shim.ts`: references to `workshop` updated to `baixo`.
- hkit bridge extension (in `apps/baixo/lib/baixo/extensions/hkit_bridge.ex`): calls `baixo` CLI/JSON, passes `TRACEPARENT`.

### 3.6 Skills Updates

All skills in `skills/` that reference `hkit-orchestrate`, `workshop`, `orchestrator` updated:
- `skills/orchestrate/SKILL.md`: `name: baixo-orchestrate` (or keep `hkit-orchestrate` if it calls hkit; clarify in spec)
- References to `mix workshop.*` -> `mix baixo.*`
- References to `Workshop.*` modules -> `Baixo.*`

### 3.7 Documentation

- `docs/vision/workshop-revamp.md` -> `docs/vision/baixo-revamp.md` (or add section)
- `docs/apps/workshop/` -> `docs/apps/baixo/`
- `docs/INDEX.md`: update links
- `README.md` at repo root: update project structure
- `VISION_AND_MVP.md`: roadmap entry for R2

## 4. Compatibility Alias Period

- Duration: at least one milestone (V2-S3 completion).
- `mix workshop.*` tasks exist as thin wrappers calling `mix baixo.*` with deprecation warning.
- `WORKSHOP_*` env vars read as fallback for `BAIXO_*`.
- Unix socket `workshop.sock` symlink to `baixo.sock` (optional).
- Old module names `Workshop.*` NOT aliased — hard rename to force migration.

## 5. Verification

### Grep-based AC
```bash
# Should return 0 (only docs/reports/ and alias wrappers allowed)
grep -rIl "workshop\|orchestrator" --exclude-dir={target,_build,deps,node_modules,.git,.storage,docs/reports} . | grep -v "docs/reports" | grep -v "alias wrapper"
```

### REAL Verification AC
```bash
# Build and run
cd apps/baixo && mix deps.get && mix compile
mix baixo.demo          # New command works
mix workshop.demo       # Alias wrapper works (deprecation warning)
cd ../..
./target/debug/hkit verify --diff --ratchet --layer all --repo .  # Full verify passes
mise run baixo:check    # All checks green
```

## 6. Dependencies & Priority

Per `VISION_AND_MVP.md` roadmap:
- **R1 (cavaco)** → **R5 (clave MVP)** → **R2 (baixo)** → **R3 (barulho)** → **R4 (afina)**
- R2 depends on R1 (agent app exists) and R5 (secrets for dogfood).
- R2 blocks R3 (barulho CLI needs baixo for dogfood integration test).

## 7. Tasks (for implementation phase)

| Task | Deliverable | ACs |
|------|-------------|-----|
| T01 | Move `projects/orchestrator` -> `apps/baixo`, update `mix.exs`, module prefixes | AC-1, AC-2 |
| T02 | Update SQLite schema, event log, config keys, Unix socket path | AC-1, AC-2 |
| T03 | Add `mix baixo.*` tasks; create `mix workshop.*` alias wrappers | AC-3, AC-4 |
| T04 | Update mise tasks, `.harness/baixo/config.yaml`, adapters, skills | AC-3 |
| T05 | Update all docs, `docs/INDEX.md`, `VISION_AND_MVP.md` | AC-5 |
| T06 | Run REAL verification: `mix baixo.demo`, `mix workshop.demo`, `hkit verify` | AC-6 |

## 8. Non-Goals (Reiteration)

- No code logic changes beyond rename.
- No R1, R3, R4, R5 implementation.
- No GitHub repo rename.
- No web UI (separate INTENT).
