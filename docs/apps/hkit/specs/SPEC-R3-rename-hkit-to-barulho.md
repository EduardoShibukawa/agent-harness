---
type: Spec
id: SPEC-R3
title: Rename hkit to Barulho
description: Rename the Rust core/CLI from `crates/hkit-core`/`hkit-cli` to `barulho-core`/`barulho-cli`, binary `barulho`, keep `hkit` alias/symlink for at least one milestone; `HKIT_*` env vars keep working as aliases; `hkit-*` skills and data-ml `hkit-*` scripts get `barulho-*` names.
rag_index: false
tags: [spec, rename, barulho, hkit, rust, cli, barulho-universe]
related:
  - VISION_AND_MVP.md
  - docs/apps/workshop/specs/SPEC-R2-rename-orchestrator-to-baixo.md
  - docs/apps/hkit/specs/SPEC-R4-afina-subcommand.md
  - docs/apps/hkit/specs/SPEC-R5-clave-secrets-vault.md
  - docs/vision/hkit-revamp.md
  - docs/INDEX.md
  - crates/hkit-core/
  - crates/hkit-cli/
  - data-ml/pyproject.toml
  - skills/
  - adapters/
  - mise.toml
updated: 2026-12-22T00:00:00Z
---

# SPEC-R3 — Rename hkit to Barulho

> **Stage:** `R3` of Barulho Universe rename sequence (after SPEC-R2 `baixo`, before SPEC-R4 `afina`)  
> **Scope:** Documentation and rename specification only. No code changes in this spec.  
> **Depends on:** SPEC-R2 (baixo) for orchestrator rename; SPEC-R5 (clave MVP) for secrets used by CLI.

---

## 1. Problem & Motivation

The project is being renamed into the "Barulho" universe. The Rust core/CLI currently lives at:
- **Crates:** `crates/hkit-core/`, `crates/hkit-cli/`
- **Binary:** `hkit` (installed at `~/.local/bin/hkit`)
- **Env vars:** `HKIT_*` (e.g., `HKIT_REPO`, `HKIT_DISPATCH_DEPTH`, `HKIT_NO_WRAP`)
- **Plugin namespace:** `hkit-*` (e.g., `hkit-dream`, `hkit-judge`, `hkit-medallion`, `hkit-verify-*`)
- **Skills:** `hkit-dream-loop`, `hkit-bootstrap-dream-loop`, etc.
- **Data-ml package:** `hkit-data` (pyproject.toml)
- **Config:** `.harness/config.yaml` (legacy `harness.yaml`)

This must become:
- **Crates:** `crates/barulho-core/`, `crates/barulho-cli/`
- **Binary:** `barulho` (installed at `~/.local/bin/barulho`)
- **Alias:** `hkit` symlink/alias at `~/.local/bin/hkit` → `barulho` for at least one milestone
- **Env vars:** `BARULHO_*` as primary; `HKIT_*` kept as working aliases (read both, prefer `BARULHO_*`)
- **Plugin namespace:** `barulho-*` (e.g., `barulho-dream`, `barulho-judge`, `barulho-medallion`, `barulho-verify-*`)
- **Skills:** `barulho-dream-loop`, `barulho-bootstrap-dream-loop`, etc.
- **Data-ml package:** `barulho-data` (optional, low priority — can stay `hkit-data`)
- **Config:** `.barulho/config.yaml` (legacy `.harness/config.yaml` and `harness.yaml` still read)

The name "barulho" (noise/racket) represents the repo + Rust core/CLI — the audible surface of the system.

---

## 2. Design Goals & Hard Non-Goals

### Goals
- Document the complete rename surface for the Rust core/CLI and all touchpoints.
- Define compatibility alias period: `hkit` binary, `HKIT_*` env vars, `hkit-*` plugin names, and `hkit-data` package remain functional for at least one milestone.
- Specify grep-based acceptance criterion: **no stale `hkit`/`HKIT_` references outside `docs/reports/`** after migration (except intentional aliases).
- Specify real verification AC: `barulho verify --diff --ratchet --layer all --repo .` AND `hkit verify --diff --ratchet --layer all --repo .` both work identically during alias period.
- Measure and document impact with real numbers (grep counts).

### Non-Goals (Hard Constraints)
- **No code changes** in this spec — implementation is a separate execution slice.
- **No GitHub repo rename** — owner action only.
- **No changes to `data-ml` package name** — optional, low priority (can stay `hkit-data`).
- **No changes to Elixir orchestrator** — covered by SPEC-R2.
- **No SPEC-R4 (afina) or SPEC-R5 (clave) work** — separate specs.

---

## 3. Impact Measurement (Real Numbers)

### 3.1. File Count (grep -rIl)
```bash
grep -rIl hkit --exclude-dir={target,_build,deps,node_modules,.git,.storage} . | wc -l
```
**Result: 735 files** contain "hkit"

### 3.2. Occurrence Count (grep -rI)
```bash
grep -rI hkit --exclude-dir={target,_build,deps,node_modules,.git,.storage} . | wc -l
```
**Result: 5,555 occurrences** of "hkit"

### 3.3. Key Places by Category

| Category | Files | Key Files |
|----------|-------|-----------|
| **Rust Crates** | ~120 | `crates/hkit-core/Cargo.toml`, `crates/hkit-cli/Cargo.toml`, `crates/hkit-cli/src/main.rs`, `crates/hkit-cli/src/cli.rs`, all `crates/hkit-cli/src/*.rs` |
| **Data-ML (Python)** | ~80 | `data-ml/pyproject.toml`, `data-ml/src/hkit_data/*.py`, `data-ml/tests/*.py` |
| **Skills** | 8 | `skills/*/SKILL.md` (all reference `hkit dream`, `hkit route`, etc.) |
| **Adapters** | ~12 | `adapters/*.ts`, `adapters/*.json` (hook configs reference `hkit hook`, `hkit verify`) |
| **Schemas** | ~5 | `schemas/*.schema.json` (descriptions, examples) |
| **Docs (specs, reports, INDEX)** | ~200 | `docs/specs/*.md`, `docs/reports/*.md`, `docs/INDEX.md`, `docs/architecture/*.md` |
| **VISION/AGENTS** | 3 | `VISION_AND_MVP.md`, `AGENTS.md`, `projects/orchestrator/AGENTS.md` |
| **CI/Config** | ~10 | `mise.toml`, `.harness/config.yaml`, `.github/workflows/`, `Cargo.toml` (workspace) |
| **Scripts/Tools** | ~15 | Shell scripts, `hkit` wrapper scripts, installation scripts |

### 3.4. Env Var References
```bash
grep -r "HKIT_" --exclude-dir={target,_build,deps,node_modules,.git,.storage} . | wc -l
```
**Result: ~45 occurrences** across `crates/hkit-cli/src/*.rs`, `adapters/*.ts`, `data-ml/src/hkit_data/*.py`, `mise.toml`, docs.

### 3.5. Binary/Command References
```bash
grep -r "\bhkit\b" --exclude-dir={target,_build,deps,node_modules,.git,.storage} . | grep -v "hkit-" | wc -l
```
**Result: ~1,200 occurrences** of bare `hkit` command (vs `hkit-*` plugins).

---

## 4. Rename Surface (All References to Update)

### 4.1. File System & Crates
| Current | Target |
|---------|--------|
| `crates/hkit-core/` | `crates/barulho-core/` |
| `crates/hkit-cli/` | `crates/barulho-cli/` |
| `Cargo.toml` (workspace members) | Update member paths |
| `~/.local/bin/hkit` | `~/.local/bin/barulho` + symlink `~/.local/bin/hkit` → `barulho` |

### 4.2. Cargo.toml & Crate Metadata
```toml
# crates/barulho-core/Cargo.toml
[package]
name = "barulho-core"
version = "0.1.0"
edition = "2021"

# crates/barulho-cli/Cargo.toml
[package]
name = "barulho-cli"
version = "0.1.0"
edition = "2021"

[dependencies]
barulho-core = { path = "../barulho-core" }
```

### 4.3. Binary Name & Installation
- `[[bin]]` in `barulho-cli/Cargo.toml`: `name = "barulho"`
- `hkit install-user` → installs `barulho` binary + creates `hkit` symlink
- `hkit uninstall-user` → removes both `barulho` and `hkit` symlink
- During alias period: `hkit` symlink points to `barulho` binary

### 4.4. Environment Variables
| Current | Target | Alias Behavior |
|---------|--------|----------------|
| `HKIT_REPO` | `BARULHO_REPO` | Read both; `BARULHO_*` takes precedence |
| `HKIT_DISPATCH_DEPTH` | `BARULHO_DISPATCH_DEPTH` | Read both |
| `HKIT_NO_WRAP` | `BARULHO_NO_WRAP` | Read both |
| `HKIT_COMPACT` | `BARULHO_COMPACT` | Read both |
| `HKIT_OUTPUT` | `BARULHO_OUTPUT` | Read both |
| `HKIT_DATA_ML_DIR` | `BARULHO_DATA_ML_DIR` | Read both |
| `HKIT_*` (any) | `BARULHO_*` | Generic: read `BARULHO_<SUFFIX>` first, fall back to `HKIT_<SUFFIX>` |

Implementation: in `config.rs` / `main.rs` env var resolution, check `BARULHO_*` first, then `HKIT_*`.

### 4.5. Plugin Namespace (`hkit-*` → `barulho-*`)
| Current Plugin | Target Plugin | Notes |
|----------------|---------------|-------|
| `hkit-dream` | `barulho-dream` | Entry point in `data-ml/pyproject.toml` |
| `hkit-judge` | `barulho-judge` | |
| `hkit-medallion` | `barulho-medallion` | |
| `hkit-redact` | `barulho-redact` | |
| `hkit-verify-etl` | `barulho-verify-etl` | |
| `hkit-verify-ui` | `barulho-verify-ui` | |
| `hkit-verify-cli` | `barulho-verify-cli` | |
| `hkit-verify-api` | `barulho-verify-api` | |
| `hkit-harness2` | `barulho-harness2` | |
| `hkit-mcp` | `barulho-mcp` | |
| `hkit-skills` | `barulho-skills` | |
| `hkit-feature-usage` | `barulho-feature-usage` | |

**Dispatcher logic (in `main.rs`):** During alias period, accept both `hkit-*` and `barulho-*` plugin names. Resolve `hkit-foo` → `barulho-foo` with deprecation warning.

### 4.6. Skills (`hkit-*` → `barulho-*`)
| Current Skill ID | Target Skill ID |
|------------------|-----------------|
| `hkit-dream-loop` | `barulho-dream-loop` |
| `hkit-bootstrap-dream-loop` | `barulho-bootstrap-dream-loop` |
| `hkit-hook-hints` | `barulho-hook-hints` |
| `hkit-orchestrate` | `barulho-orchestrate` |
| `hkit-reflect` | `barulho-reflect` |
| `hkit-review` | `barulho-review` |
| `hkit-release` | `barulho-release` |
| `hkit-verify` | `barulho-verify` |

Skill files: `skills/*/SKILL.md` frontmatter `name:` field and all internal references.

### 4.7. Data-ML Package (Optional, Low Priority)
```toml
# data-ml/pyproject.toml — optional change
[project]
name = "barulho-data"  # or keep "hkit-data"
version = "0.1.0"
```
**Decision:** Keep as `hkit-data` for now (low priority). Only entry point scripts renamed to `barulho-*`.

### 4.8. Config Files
| Current | Target | Alias |
|---------|--------|-------|
| `.harness/config.yaml` | `.barulho/config.yaml` | Read both; `.barulho/` takes precedence |
| `harness.yaml` (legacy root) | — | Still read as fallback |

### 4.9. Adapters & Hook Configs
- `adapters/antigravity_hooks.json`: `command: "hkit hook pre"` → `barulho hook pre` (alias kept)
- `adapters/claude_settings.json`: same
- `adapters/codex_hooks.json`: same
- `adapters/opencode_plugin.ts`: spawns `hkit run wrap` → `barulho run wrap`
- `adapters/pi_extension.ts`: same
- `adapters/agent_shim.ts`: same
- `adapters/curator_automation.json`: same

### 4.10. Documentation & Specs
All `docs/specs/*.md`, `docs/reports/*.md`, `docs/architecture/*.md`, `docs/INDEX.md`, `VISION_AND_MVP.md`, `AGENTS.md` — update references from `hkit` to `barulho` (except in historical `docs/reports/` which are archival).

### 4.11. CI / Mise Tasks
- `mise.toml`: tasks like `hkit-verify`, `hkit-doctor` → `barulho-verify`, `barulho-doctor` (keep `hkit-*` as aliases during transition)
- GitHub Actions: workflow steps calling `hkit` → `barulho` (with `hkit` alias working)

---

## 5. Compatibility Alias Period

- **Duration:** At least one milestone (MVP → V1 → V2/Vn per VISION_AND_MVP.md).
- **Binary:** `hkit` symlink at `~/.local/bin/hkit` → `barulho`.
- **Env vars:** `HKIT_*` read as fallback after `BARULHO_*`.
- **Plugins:** Dispatcher accepts `hkit-foo` → resolves to `barulho-foo` with stderr warning: `WARNING: 'hkit-foo' is deprecated; use 'barulho-foo'` (once per session).
- **Skills:** `hkit install-user` installs both `hkit-*` and `barulho-*` skill names (symlinks or duplicates).
- **Config:** `.harness/config.yaml` and `harness.yaml` still read; `.barulho/config.yaml` preferred.
- **Data-ml package:** `hkit-data` name kept; only entry points renamed.

---

## 6. Acceptance Criteria

### 6.1. Grep-Based AC (Documentation/Spec Level)
```bash
# After migration, excluding intentional aliases and docs/reports/
grep -rIl "hkit" --exclude-dir={target,_build,deps,node_modules,.git,.storage,docs/reports} . | grep -vE "(hkit.*alias|HKIT_.*fallback|symlink)" | wc -l
```
**Must return 0** (only alias/shim code remains).

### 6.2. Real Verification AC (Implementation Level)
```bash
# Both must work identically during alias period
barulho verify --diff --ratchet --layer all --repo .
hkit verify --diff --ratchet --layer all --repo .

# Both must exit 0 with identical output (modulo deprecation warning on hkit)
barulho doctor --repo .
hkit doctor --repo .

# Plugin dispatch
barulho dream status --repo .
hkit dream status --repo .  # warns, delegates to barulho-dream

# Env var fallback
BARULHO_REPO=. barulho route --pool orchestrator --format json
HKIT_REPO=. hkit route --pool orchestrator --format json  # works via fallback
```

### 6.3. Build & Test AC
- `cargo build -p barulho-cli` succeeds.
- `cargo test -p barulho-core -p barulho-cli` passes.
- `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings` passes.
- `cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q` passes.
- `mise run test-all` and `mise run ci-gate` pass.

---

## 7. Dependencies & Ordering

| Spec | Name | Dependency |
|------|------|------------|
| SPEC-R1 | Cavaco (minimal agent) | Before R2 |
| SPEC-R5 | Clave (secrets vault MVP) | Before R2 |
| SPEC-R2 | Baixo (orchestrator rename) | Before R3 |
| SPEC-R3 | Barulho (this spec) | After R2 |
| SPEC-R4 | Afina (adaptive harness) | After R3 |

**Suggested program order:** R1 → R5 → R2 → R3 → R4

---

## 8. Open Questions (for Owner Decision)

1. **Data-ml package rename:** `hkit-data` → `barulho-data`? Task says "optional, low priority" — keep as-is for now.
2. **Crate publishing:** If `hkit-core`/`hkit-cli` were published to crates.io, handle name transfer (owner action).
3. **Symlink vs wrapper script:** `hkit` alias as symlink (simple) or wrapper script (can print deprecation warning)? Task says "alias/symlink" — symlink is simpler; wrapper adds warning capability.
4. **Config dir:** `.barulho/` vs `.harness/` — task says both read, `.barulho/` preferred.
5. **Version scheme:** `barulho` starts at `0.1.0` or inherits `hkit` version?

---

## 9. Related Specs & Documents

- **SPEC-R1** (cavaco): Minimal extensible Elixir agent (separate worker)
- **SPEC-R2**: Rename orchestrator → `baixo`
- **SPEC-R4**: `barulho afina` subcommand (bootstrap + evolution)
- **SPEC-R5**: `clave` secrets vault (MVP: import from `~/.pi/agent/auth.json`, `opencode` auth)
- **VISION_AND_MVP.md**: Program milestones, updated with priority order
- **docs/vision/hkit-revamp.md**: "Naming: the Barulho universe" paragraph
- **docs/INDEX.md**: Spec index rows added
