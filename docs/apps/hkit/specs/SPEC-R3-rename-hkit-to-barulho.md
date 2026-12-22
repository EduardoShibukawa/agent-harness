---
type: Spec
id: SPEC-R3
title: "Rename hkit to Barulho (Rust Core/CLI)"
description: "Renames the Rust harness toolkit: crates/hkit-core -> barulho-core, crates/hkit-cli -> barulho-cli, binary hkit -> barulho (with hkit alias/symlink for one milestone). HKIT_* env vars keep working as aliases. hkit-* skills and data-ml hkit-* scripts get barulho-* names. data-ml stays data-ml (package rename optional, low priority)."
rag_index: false
tags: [spec, rename, barulho, rust, cli, barulho-universe]
related:
  - docs/INTENT-V2.md
  - docs/vision/hkit-revamp.md
  - docs/adr/ADR-H01-rust-functional-core-and-polyglot-split.md
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/apps/hkit/specs/SPEC-H75-hkit-dogfood-and-observability.md
  - docs/apps/hkit/specs/SPEC-R4-afina-subcommand.md
  - docs/apps/hkit/specs/SPEC-R5-clave-secrets-vault.md
  - docs/apps/workshop/specs/SPEC-R2-rename-orchestrator-to-baixo.md
updated: 2026-12-22T00:00:00Z
horizon: V2
adrs: [ADR-H01, ADR-H07]
status: draft
acs:
  AC-1: "Crates renamed: barulho-core, barulho-cli; binary barulho; hkit symlink/alias works for one milestone; cargo build -p barulho-cli succeeds."
  AC-2: "All internal references updated: hkit-core -> barulho-core, hkit-cli -> barulho-cli, HKIT_* -> BARULHO_* (with HKIT_* aliases), hkit_* -> barulho_* in code."
  AC-3: "Installed shims: ~/.local/bin/barulho (primary), ~/.local/bin/hkit (symlink); hkit install-user installs both; HKIT_* env vars still recognized."
  AC-4: "data-ml package: hkit_data -> barulho_data (optional, low priority); hkit-* script entry points -> barulho-*; hkit-judge -> barulho-judge, etc."
  AC-5: "Adapters: opencode_plugin.ts, pi_extension.ts, agent_shim.ts reference barulho binary; HKIT_BIN env var defaults to barulho; HKIT_* aliases work."
  AC-6: "Skills: hkit-* skills renamed to barulho-* (name field, file references, command examples)."
  AC-7: "Grep-based AC: no stale 'hkit' references outside docs/reports/, alias shims, and HKIT_* alias handling code."
  AC-8: "REAL verification: barulho verify --diff --ratchet --layer all --repo . works; hkit verify --diff --ratchet --layer all --repo . (alias) works; cargo test -q passes."

---

# SPEC-R3 — Rename hkit to Barulho

> **Status:** draft. This is the most invasive rename (774 files, 5915 occurrences measured).

## 1. Context

- **barulho** = repo + Rust core/CLI (the "noise" — the harness toolkit that makes itself heard).
- Current: `crates/hkit-core/`, `crates/hkit-cli/`, binary `hkit`, `HKIT_*` env vars, `hkit-*` skills, `data-ml/src/hkit_data/`, `hkit-*` scripts.
- Target: `crates/barulho-core/`, `crates/barulho-cli/`, binary `barulho`, `BARULHO_*` env vars (with `HKIT_*` aliases), `barulho-*` skills, `data-ml/src/barulho_data/` (optional), `barulho-*` scripts.
- `hkit` alias/symlink kept for at least one milestone for compatibility.
- `data-ml` package rename is optional and low priority; if done, `hkit_data` -> `barulho_data`.

## 2. Impact Measurement (Real Numbers)

```bash
$ grep -rIl hkit --exclude-dir={target,_build,deps,node_modules,.git,.storage} . | wc -l
774

$ grep -rI "hkit" --exclude-dir={target,_build,deps,node_modules,.git,.storage} . | wc -l
5915
```

### Key Places (Top Categories)

| Category | Files | Notes |
|----------|-------|-------|
| Rust crates (core + CLI) | ~120 | All `crates/hkit-*` source, tests, Cargo.toml |
| data-ml (Python) | ~80 | `data-ml/src/hkit_data/*.py`, tests, `pyproject.toml`, `uv.lock` |
| Adapters (TS) | ~15 | `adapters/*.ts`, `*.test.ts`, `harness_root.ts` |
| Mise tasks | 1 file | `mise.toml` (12+ task definitions) |
| Skills | 8 files | All `skills/*/SKILL.md` (name, commands, refs) |
| Schemas | ~5 | JSON schemas referencing `hkit` |
| Harness configs | ~5 | `.harness/config.yaml`, `packs/*.json` |
| Templates | 3 | `templates/*.md` |
| Docs (specs, vision, INDEX) | ~50 | `docs/**/*.md`, `VISION_AND_MVP.md` |
| CI/CD | 1 | `.github/workflows/ci.yml` |
| Scripts | ~5 | `scripts/*.ts`, `harness/*.py` |
| AGENTS.md | 1 | Root instructions |

## 3. Detailed Changes

### 3.1 Crate Structure

```
crates/
├── barulho-core/              # was hkit-core
│   ├── Cargo.toml             # name = "barulho-core"
│   └── src/                   # all modules unchanged, just crate name
├── barulho-cli/               # was hkit-cli
│   ├── Cargo.toml             # name = "barulho-cli", dependency: barulho-core
│   ├── src/
│   │   ├── main.rs            # [[bin]] name = "barulho"
│   │   └── ...                # all internal references updated
│   └── tests/                 # all tests updated
```

**Cargo.toml workspace** (`Cargo.toml` at root):
```toml
[workspace]
members = [
  "crates/barulho-core",
  "crates/barulho-cli",
  # ... other members
]

[workspace.package]
name = "barulho"  # for cargo metadata
```

### 3.2 Binary & Aliases

- **Primary binary**: `barulho` (installed to `~/.local/bin/barulho`)
- **Compatibility symlink**: `~/.local/bin/hkit` -> `barulho` (for one milestone)
- **`hkit install-user`**: installs both; prints deprecation notice for `hkit` symlink
- **Env var `HKIT_BIN`**: defaults to `barulho`; if set to `hkit`, works via symlink

### 3.3 Environment Variables

| Old | New | Alias Handling |
|-----|-----|----------------|
| `HKIT_BIN` | `BARULHO_BIN` | Read `HKIT_BIN` as fallback |
| `HKIT_OTEL_JSONL` | `BARULHO_OTEL_JSONL` | Read `HKIT_*` as fallback |
| `HKIT_AUTO_VERIFY` | `BARULHO_AUTO_VERIFY` | Read `HKIT_*` as fallback |
| `HKIT_BUILD_SHA` | `BARULHO_BUILD_SHA` | Read `HKIT_*` as fallback |
| `HKIT_LOAD_GUARD` | `BARULHO_LOAD_GUARD` | Internal; both checked |
| `HKIT_*` (all) | `BARULHO_*` | **All** `HKIT_*` read as aliases indefinitely |

Implementation pattern (in `crates/barulho-cli/src/config.rs` or similar):
```rust
fn get_env(key: &str) -> Option<String> {
    std::env::var(format!("BARULHO_{}", key)).ok()
        .or_else(|| std::env::var(format!("HKIT_{}", key)).ok())
}
```

### 3.4 Data-ML Package (Optional, Low Priority)

If package rename approved:
- `data-ml/src/hkit_data/` -> `data-ml/src/barulho_data/`
- `pyproject.toml`: `name = "barulho-data"` (publish name)
- Entry points: `hkit-*` -> `barulho-*` (e.g., `hkit-judge` -> `barulho-judge`)
- Imports: `from hkit_data import ...` -> `from barulho_data import ...`
- **If not renamed**: keep `hkit_data` package; only entry points get `barulho-*` aliases.

### 3.5 Scripts Entry Points (data-ml/scripts/ or pyproject.toml)

| Old | New |
|-----|-----|
| `hkit-judge` | `barulho-judge` |
| `hkit-medallion` | `barulho-medallion` |
| `hkit-redact` | `barulho-redact` |
| `hkit-harness2` | `barulho-harness2` |
| `hkit-curate` | `barulho-curate` |
| `hkit-verify` | `barulho-verify` |
| `hkit-intel` | `barulho-intel` |
| `hkit-hook` | `barulho-hook` |
| `hkit-route` | `barulho-route` |

All old names kept as `console_scripts` aliases pointing to same functions for one milestone.

### 3.6 Adapters (TypeScript)

- `adapters/opencode_plugin.ts`: `HKIT_BIN` default -> `barulho`; `HKIT_*` aliases passed through.
- `adapters/pi_extension.ts`: same.
- `adapters/agent_shim.ts`: references to `hkit` binary -> `barulho`.
- `adapters/harness_root.ts`: `findHarnessRoot` unchanged; config file names unchanged (`.harness/config.yaml`).
- Hook configs (`antigravity_hooks.json`, `claude_settings.json`, `codex_hooks.json`): command `hkit` -> `barulho` (with `hkit` alias working).

### 3.7 Skills (All 8 skills in `skills/`)

Each skill's `name` field and all command examples updated:

| Old Skill Name | New Skill Name |
|----------------|----------------|
| `hkit-dream-loop` | `barulho-dream-loop` |
| `hkit-hook-hints` | `barulho-hook-hints` |
| `hkit-verify` | `barulho-verify` |
| `hkit-reflect` | `barulho-reflect` |
| `hkit-release` | `barulho-release` |
| `hkit-review` | `barulho-review` |
| `hkit-bootstrap-dream-loop` | `barulho-bootstrap-dream-loop` |
| `hkit-orchestrate` | `barulho-orchestrate` |

- `hkit install-user` installs skills with new names.
- Old skill names kept as aliases in `roles.json` for one milestone.

### 3.8 Mise Tasks (mise.toml)

```toml
# New primary tasks
[tasks."barulho:doctor"]
run = "barulho doctor --repo ."

[tasks."barulho:verify"]
run = "barulho verify --diff --ratchet --layer all --repo ."

[tasks."barulho:intel"]
run = "barulho intel --diff --jit --repo ."

[tasks."barulho:stop"]
run = "barulho hook stop --repo ."

[tasks."barulho:build"]
run = "cargo build --release -p barulho-cli"

[tasks.install]
run = [
  "BARULHO_BUILD_SHA=$(git describe --always --dirty --abbrev=12) cargo build --release -p barulho-cli",
  "mkdir -p ~/.local/bin && rm -f ~/.local/bin/barulho ~/.local/bin/hkit && cp target/release/barulho ~/.local/bin/barulho && ln -sf barulho ~/.local/bin/hkit",
  "uv tool install --reinstall ./data-ml",
  "~/.local/bin/barulho install-user",
]

# Deprecated aliases (one milestone)
[tasks."hkit:doctor"]
run = "echo 'WARNING: hkit:* tasks deprecated; use barulho:*' && mise run barulho:doctor"
# ... similarly for hkit:verify, hkit:intel, hkit:stop
```

### 3.9 Schemas

- `schemas/harness_config.schema.json`: no change (config file name unchanged).
- `schemas/*.json`: any `hkit` references in descriptions/examples updated to `barulho`.
- New schema `schemas/barulho_config.schema.json` optional (alias).

### 3.10 Documentation

- `docs/vision/hkit-revamp.md` -> `docs/vision/barulho-revamp.md` (or add "Naming" section).
- `docs/apps/hkit/` -> `docs/apps/barulho/`
- `docs/INDEX.md`: update all links.
- `VISION_AND_MVP.md`: roadmap entry, "Naming: the Barulho universe" paragraph.
- All specs in `docs/apps/hkit/specs/` moved to `docs/apps/barulho/specs/` (or updated in place with references).
- `README.md`: update project structure, binary name.

## 4. Compatibility Alias Period

- **Duration**: at least one milestone (V2-S1 completion, hkit dogfood baseline).
- **Binary**: `hkit` symlink to `barulho` in `~/.local/bin/`.
- **Env vars**: All `HKIT_*` read as aliases for `BARULHO_*` indefinitely (no breakage).
- **Skills**: Old `hkit-*` skill names in `roles.json` as aliases.
- **Mise tasks**: `hkit:*` tasks as deprecated wrappers.
- **Data-ml entry points**: `hkit-*` console scripts as aliases.
- **Adapters**: `HKIT_BIN` defaulting to `barulho` but respecting explicit `HKIT_BIN=hkit`.

## 5. Verification

### Grep-based AC
```bash
# Should only find: docs/reports/, alias handling code, hkit symlink creation, deprecated wrappers
grep -rIl "hkit" --exclude-dir={target,_build,deps,node_modules,.git,.storage} . \
  | grep -v "docs/reports" \
  | grep -v "alias\|compat\|deprecat\|HKIT_\* fallback" \
  | wc -l
# Expected: 0
```

### REAL Verification AC
```bash
# Build
cargo build -p barulho-cli
# or full workspace
cargo build --workspace

# Primary binary
./target/debug/barulho verify --diff --ratchet --layer all --repo .
# Exit code 0, no errors

# Alias binary
./target/debug/hkit verify --diff --ratchet --layer all --repo .
# (symlink or wrapper) Exit code 0, no errors

# Full test suite
cargo test -q
mise run barulho:verify
mise run test-all
```

## 6. Dependencies & Priority

Per `VISION_AND_MVP.md` roadmap:
- **R1 (cavaco)** → **R5 (clave MVP)** → **R2 (baixo)** → **R3 (barulho)** → **R4 (afina)**
- R3 depends on R2 (baixo exists for dogfood integration) and R5 (clave for secrets in dogfood).
- R3 is the most invasive; schedule after R2 stabilizes.

## 7. Tasks (for implementation phase)

| Task | Deliverable | ACs |
|------|-------------|-----|
| T01 | Rename crates: `hkit-core` -> `barulho-core`, `hkit-cli` -> `barulho-cli`; update `Cargo.toml` workspace | AC-1, AC-2 |
| T02 | Binary rename: `hkit` -> `barulho`; add `hkit` symlink in `install-user` | AC-1, AC-3 |
| T03 | Env var aliases: `BARULHO_*` primary, `HKIT_*` fallback everywhere | AC-2, AC-3 |
| T04 | Data-ml: rename package (optional) + entry points `hkit-*` -> `barulho-*` with aliases | AC-4 |
| T05 | Adapters: update `HKIT_BIN` default, pass `HKIT_*` aliases | AC-5 |
| T06 | Skills: rename all 8 skills to `barulho-*`; update `roles.json` aliases | AC-6 |
| T07 | Mise tasks: `barulho:*` primary, `hkit:*` deprecated wrappers | AC-3, AC-7 |
| T08 | Schemas, docs, INDEX, VISION_AND_MVP, README | AC-7 |
| T09 | REAL verification: `barulho verify`, `hkit verify`, `cargo test`, `mise run test-all` | AC-8 |

## 8. Non-Goals

- No code logic changes beyond rename.
- No R1, R2, R4, R5 implementation.
- No GitHub repo rename (owner action).
- `data-ml` package rename is optional; spec covers both cases.
