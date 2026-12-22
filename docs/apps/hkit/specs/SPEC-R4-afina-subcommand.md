---
type: Spec
id: SPEC-R4
title: Afina Subcommand — Adaptive Harness Bootstrap & Evolution
description: Add `barulho afina` subcommand for adaptive harness: bootstrap (`init`/`attach`) + evolution (`dream`, self-improvement). The name "afina" (tunes) reflects tuning the harness to the project.
rag_index: false
tags: [spec, afina, adaptive-harness, bootstrap, evolution, dream, self-improvement, barulho-universe]
related:
  - VISION_AND_MVP.md
  - docs/apps/hkit/specs/SPEC-R3-rename-hkit-to-barulho.md
  - docs/apps/hkit/specs/SPEC-R5-clave-secrets-vault.md
  - docs/vision/hkit-revamp.md
  - docs/INDEX.md
  - crates/hkit-cli/src/main.rs
  - crates/hkit-cli/src/config.rs
  - skills/dream_loop/SKILL.md
  - skills/bootstrap_dream_loop/SKILL.md
  - data-ml/src/hkit_data/dream.py
  - SPEC-H59 (adaptive-project-harness)
  - SPEC-H60 (project-evolution-loop)
updated: 2026-12-22T00:00:00Z
---

# SPEC-R4 — Afina Subcommand: Adaptive Harness Bootstrap & Evolution

> **Stage:** `R4` of Barulho Universe rename sequence (after SPEC-R3 `barulho`)  
> **Scope:** Documentation and specification only. No code changes in this spec.  
> **Depends on:** SPEC-R3 (barulho binary exists); SPEC-R5 (clave MVP for secrets used in bootstrap/evolution).

---

## 1. Problem & Motivation

The adaptive harness capabilities (project bootstrap via `hkit init/attach`, evolution via `hkit dream`/self-improvement) are currently scattered across:
- `hkit init` / `hkit attach` / `hkit detach` — project setup
- `hkit dream bootstrap` / `hkit dream orchestrate` / `hkit dream eval` — dream loop
- `hkit curate --improvements` — self-improvement (now `--once` only, no daemon)

These should be unified under a single `barulho afina` (tunes) subcommand that owns the **adaptive harness lifecycle**: from initial project interview to continuous evolution. The name "afina" (tunes/adjusts) reflects tuning the harness to the project's unique shape.

---

## 2. Design Goals & Hard Non-Goals

### Goals
- Define `barulho afina` as the single entry point for adaptive harness operations.
- Consolidate bootstrap (`init`, `attach`, `detach`, `doctor --config`) and evolution (`dream`, `improve`, `calibrate`) under one command namespace.
- Preserve all existing functionality — this is a reorganization, not a feature change.
- Maintain backward compatibility: `hkit init`, `hkit dream`, etc. work as aliases during transition period.
- Follow the "judgment, not volume" principle: minimal CLI surface, maximal composability.

### Non-Goals (Hard Constraints)
- **No new features** — only reorganization of existing commands.
- **No daemon** — self-improvement stays `--once` (SPEC-H60, ADR-H02).
- **No code changes in this spec** — implementation is separate.
- **No changes to `data-ml` internals** — `hkit-dream` / `barulho-dream` plugin unchanged.
- **No SPEC-R5 (clave) work** — separate spec, but afina will use chave for secret injection during bootstrap.

---

## 3. Command Structure

### 3.1. Top-Level: `barulho afina`

```bash
barulho afina <SUBCOMMAND> [OPTIONS]

SUBCOMMANDS:
  bootstrap     Project setup: init, attach, detach, doctor-config
  evolve        Continuous evolution: dream, improve, calibrate, status
  help          Show help for afina or a subcommand
```

### 3.2. `barulho afina bootstrap` — Project Setup

```bash
barulho afina bootstrap <ACTION> [OPTIONS]

ACTIONS:
  init          Interactive project interview → writes .barulho/config.yaml (confirmed)
  attach        Attach harness to existing project (non-interactive, uses defaults)
  detach        Remove harness config and shims (clean uninstall)
  doctor-config Validate .barulho/config.yaml against schema, report drift

OPTIONS (common):
  --profile <frontier|middle|local>    Harness profile (default: middle)
  --repo <PATH>                        Git repo root (default: cwd)
  --yes / -y                           Skip confirmations (attach only)
  --format <normal|compact|json>       Output format
```

**Behavior:**
- `init`: Runs conversational setup (SPEC-H59), writes `.barulho/config.yaml` only after owner confirmation. Installs host shims (hooks, skills) per profile.
- `attach`: Non-interactive, applies profile defaults, writes config, installs shims.
- `detach`: Removes `.barulho/`, uninstalls global shims (`barulho uninstall-user`), cleans `.storage/`.
- `doctor-config`: Validates config against `schemas/harness_config.schema.json`, checks pack versions, reports drift vs. profile defaults.

### 3.3. `barulho afina evolve` — Continuous Evolution

```bash
barulho afina evolve <ACTION> [OPTIONS]

ACTIONS:
  dream         Run dream loop (delegates to barulho-dream plugin)
  improve       Run one-shot self-improvement (--once, no daemon)
  calibrate     Run skill/project calibration (E4/E5: library, surface, MCP)
  status        Show evolution status: last run, open proposals, skill health

OPTIONS (common):
  --repo <PATH>                        Git repo root (default: cwd)
  --level <1|2|3>                      Dream loop level (default: 2)
  --max-iters <N>                      Max iterations (default: 10)
  --token-budget <N>                   Token budget (default: 500000)
  --format <normal|compact|json>       Output format
```

**Behavior:**
- `dream`: Delegates to `barulho-dream` plugin (via dispatcher). Supports `bootstrap`, `orchestrate`, `eval`, `mine`, `status` sub-actions.
- `improve`: Runs `barulho curate --improvements --once` (SPEC-H60) — proposes harness/config changes as Draft PRs, never auto-applies.
- `calibrate`: Runs `barulho-mcp calibrate` + `barulho-skills calibrate` (SPEC-H36, SPEC-H60) — updates `.hkit/skills/`, `feature_catalog.json`, `laya_weights.json`.
- `status`: Reads Gold `session_signals.parquet`, `module_health.parquet`, `.storage/harness/improvements/active_candidate.json` — prints summary.

---

## 4. Mapping from Current Commands

| Current Command | New `afina` Command | Alias Period |
|-----------------|---------------------|--------------|
| `hkit init` | `barulho afina bootstrap init` | `hkit init` → delegates with warning |
| `hkit attach` | `barulho afina bootstrap attach` | `hkit attach` → delegates with warning |
| `hkit detach` | `barulho afina bootstrap detach` | `hkit detach` → delegates with warning |
| `hkit doctor --config` | `barulho afina bootstrap doctor-config` | `hkit doctor --config` → delegates |
| `hkit dream bootstrap` | `barulho afina evolve dream bootstrap` | `hkit dream ...` → delegates |
| `hkit dream orchestrate` | `barulho afina evolve dream orchestrate` | `hkit dream ...` → delegates |
| `hkit dream eval` | `barulho afina evolve dream eval` | `hkit dream ...` → delegates |
| `hkit dream mine` | `barulho afina evolve dream mine` | `hkit dream ...` → delegates |
| `hkit dream status` | `barulho afina evolve status` | `hkit dream status` → delegates |
| `hkit curate --improvements --once` | `barulho afina evolve improve` | `hkit curate --improvements` → delegates |
| `hkit curate --skills` / `hkit-mcp` | `barulho afina evolve calibrate` | delegates |

---

## 5. Integration with Clave (SPEC-R5)

`barulho afina bootstrap init/attach` will:
1. Detect if project needs provider keys (via `.barulho/config.yaml` `providers:` section).
2. Invoke `barulho chave import` (SPEC-R5) to pull keys from `~/.pi/agent/auth.json`, `opencode` auth, etc. — **read-only**, no writes to source files.
3. Inject keys into agent runtime env at execution time (via `clave` vault), never writing `.env` files.
4. Store only redacted references in `.barulho/config.yaml` (e.g., `providers: [{name: "anthropic", ref: "clave:anthropic"}]`).

---

## 6. Acceptance Criteria

### 6.1. Grep-Based AC (Documentation/Spec Level)
```bash
# After implementation, all afina commands documented and wired
grep -r "afina" --exclude-dir={target,_build,deps,node_modules,.git,.storage,docs/reports} docs/ crates/ skills/ | wc -l
# Should show afina references in CLI help, skills, docs
```

### 6.2. Real Verification AC (Implementation Level)
```bash
# Bootstrap flow
barulho afina bootstrap init --profile middle --repo . --yes
# → Creates .barulho/config.yaml, installs shims, exits 0

barulho afina bootstrap doctor-config --repo .
# → Validates config, exits 0

# Evolution flow (requires barulho-dream plugin)
barulho afina evolve dream bootstrap --name test-bot --level 1 --repo .
# → Creates .hkit/bots/test-bot/, exits 0

barulho afina evolve improve --repo . --once
# → Runs self-improvement, produces Draft PR or "no candidates", exits 0

barulho afina evolve status --repo .
# → Prints evolution status, exits 0

# Backward compatibility (during alias period)
hkit init --profile middle --repo . --yes
# → Works, prints deprecation warning, delegates to afina

hkit dream bootstrap --name test-bot --level 1 --repo .
# → Works, prints deprecation warning, delegates to afina
```

### 6.3. Build & Test AC
- `cargo build -p barulho-cli` succeeds with `afina` subcommand.
- `cargo test -p barulho-cli afina` passes (unit tests for command parsing, delegation).
- Integration test: `barulho afina bootstrap init --help` shows correct usage.

---

## 7. Dependencies & Ordering

| Spec | Name | Dependency |
|------|------|------------|
| SPEC-R1 | Cavaco | Before R2 |
| SPEC-R5 | Clave MVP | Before R2, **used by R4** |
| SPEC-R2 | Baixo | Before R3 |
| SPEC-R3 | Barulho | Before R4 |
| SPEC-R4 | Afina (this spec) | After R3, R5 |

**Suggested program order:** R1 → R5 → R2 → R3 → R4

---

## 8. Open Questions (for Owner Decision)

1. **Command naming:** `afina` (Portuguese "tunes") vs `tune` (English) — task specifies `afina`.
2. **Dream sub-actions:** Keep `dream bootstrap|orchestrate|eval|mine|status` as sub-sub-commands or flatten? Task implies `afina evolve dream <sub>`.
3. **Calibrate scope:** Include `laya` weight calibration? (SPEC-H19, SPEC-H36) — yes, under `calibrate`.
4. **Config file:** `.barulho/config.yaml` vs `.harness/config.yaml` — R3 says both read, `.barulho/` preferred. Afina writes to `.barulho/`.
5. **Skill installation:** `afina bootstrap` installs skills per profile — which skills per profile? (SPEC-H59 defines `frontier`/`middle`/`local` profiles).

---

## 9. Related Specs & Documents

- **SPEC-R3**: Rename `hkit` → `barulho` (binary, crates, plugins)
- **SPEC-R5**: `clave` secrets vault (used by `afina bootstrap` for provider keys)
- **SPEC-H59**: Adaptive Project Harness (profiles, setup interview, metrics)
- **SPEC-H60**: Project Evolution Loop (evidence → classify → propose → Draft PR)
- **SPEC-H36**: Project-Scoped Skill Calibration & MCP
- **VISION_AND_MVP.md**: Program milestones
- **docs/vision/hkit-revamp.md**: "Naming: the Barulho universe" paragraph
- **docs/INDEX.md**: Spec index rows added
