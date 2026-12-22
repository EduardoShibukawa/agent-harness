---
type: Spec
id: SPEC-R4
title: "Afina Subcommand — Adaptive Harness Bootstrap & Evolution"
description: "Adds `barulho afina` (alias `hkit afina`) subcommand for adaptive project harness: bootstrap (`init`/`attach`) + evolution (`dream`, self-improvement). Replaces standalone `hkit init`, `hkit attach`, `hkit dream`, `hkit dream bootstrap`, `hkit dream orchestrate`, `hkit dream eval`, `hkit curate --bots`. Single entry point for project harness lifecycle."
rag_index: false
tags: [spec, afina, adaptive-harness, bootstrap, evolution, dream, barulho-universe]
related:
  - docs/INTENT-V2.md
  - docs/vision/hkit-revamp.md
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/apps/hkit/specs/SPEC-H44-project-bootstrap-and-project-scope.md
  - docs/apps/hkit/specs/SPEC-H59-adaptive-project-harness.md
  - docs/apps/hkit/specs/SPEC-H60-project-evolution-loop.md
  - docs/apps/hkit/specs/SPEC-R3-rename-hkit-to-barulho.md
  - docs/apps/hkit/specs/SPEC-R5-clave-secrets-vault.md
updated: 2026-12-22T00:00:00Z
horizon: V2
adrs: [ADR-H07]
status: draft
acs:
  AC-1: "`barulho afina init` runs conversational setup, writes confirmed `.harness/config.yaml` (or legacy `harness.yaml`) and per-app configs; never writes before confirmation."
  AC-2: "`barulho afina attach` adds harness to existing repo: detects stack, proposes config, confirms, writes."
  AC-3: "`barulho afina dream bootstrap --name <slug>` creates `.hkit/bots/<slug>/{bot.yaml,dreamer.md,lucid.md,architect.md,answer-key.md}`."
  AC-4: "`barulho afina dream orchestrate --bot <path>` runs the dream loop for a bot; `--once` only, no daemon."
  AC-5: "`barulho afina dream eval --eval <answer-key> --bot <slug>` evaluates bot against answer key."
  AC-6: "`barulho afina curate --bots` reports drift vs `.storage/bots_baseline.json`; `--approve-bots` updates baseline (owner only)."
  AC-7: "`barulho afina evolve --once` runs one self-improvement cycle: eval -> diagnose -> propose -> A/B -> redacted core issue draft; no daemon, no auto-merge."
  AC-8: "All subcommands respect `HKIT_*` / `BARULHO_*` env vars; `hkit afina` alias works during compatibility period."
  AC-9: "Grep-based AC: old command names (`hkit init`, `hkit attach`, `hkit dream*`, `hkit curate --bots`) only appear in alias shims and deprecation notices."
  AC-10: "REAL verification: `barulho afina init --dry-run --repo .` works; `barulho afina dream bootstrap --name test --dry-run` works; `barulho verify --diff --ratchet --layer all --repo .` passes."

---

# SPEC-R4 — Afina Subcommand: Adaptive Harness Bootstrap & Evolution

> **Status:** draft. Consolidates `hkit init`, `hkit attach`, `hkit dream*`, `hkit curate --bots` into one coherent subcommand.

## 1. Context

- **afina** = "tunes" (adaptive harness): bootstrap + evolution. Like tuning an instrument before and during the show.
- Current fragmented commands:
  - `hkit init` / `hkit attach` (bootstrap) — SPEC-H44, SPEC-H59
  - `hkit dream bootstrap|orchestrate|eval` (evolution) — SPEC-H60, skills `dream_loop`, `bootstrap_dream_loop`
  - `hkit curate --bots` (bot governance) — SPEC-H24, SPEC-H36
- Owner wants single entry point: `barulho afina <subcommand>` (alias `hkit afina`).
- Depends on R3 (barulho rename) and R5 (clave for secrets in bootstrap).

## 2. Command Structure

```
barulho afina <SUBCOMMAND> [OPTIONS]

SUBCOMMANDS:
  init          Bootstrap a new project harness (conversational setup)
  attach        Attach harness to existing repo (detect + confirm + write)
  dream         Evolution subcommands
    bootstrap   Create a new dream bot scaffold
    orchestrate Run dream loop for a bot (--once)
    eval        Evaluate a bot against its answer key
  curate        Bot governance
    --bots      Report drift vs baseline
    --approve-bots  Update baseline (owner only)
  evolve        Self-improvement (--once)
    --once      Run one cycle: eval -> diagnose -> propose -> A/B -> draft issue
  doctor        Check harness health in current repo
  status        Show current harness config, active bots, evolution status
```

## 3. Detailed Subcommand Specs

### 3.1 `afina init` — New Project Bootstrap

```bash
barulho afina init [--repo <path>] [--profile frontier|middle|local] [--non-interactive] [--dry-run]
```

- **Conversational setup** (interactive by default): asks for project name, primary language, stack, team preferences, model profile.
- **Stack detection** (non-interactive): uses `barulho intel --jit` to detect stacks, proposes config.
- **Writes**: `.harness/config.yaml` (root) + `.harness/<app>/config.yaml` per detected app + `packs/` for languages.
- **Never writes before confirmation** (SPEC-H44, invariant).
- **Profile**: `frontier` / `middle` / `local` sets model capability tier defaults (SPEC-H59).
- **`--dry-run`**: prints proposed config to stdout, writes nothing.

### 3.2 `afina attach` — Existing Repo

```bash
barulho afina attach [--repo <path>] [--profile frontier|middle|local] [--dry-run]
```

- Runs stack detection on existing repo.
- Shows diff vs any existing `.harness/config.yaml` / `harness.yaml`.
- Prompts for confirmation before writing.
- Merges with existing config if present (preserves custom rules/skills).
- **`--dry-run`**: prints proposed changes, writes nothing.

### 3.3 `afina dream bootstrap` — Create Bot Scaffold

```bash
barulho afina dream bootstrap --name <slug> [--level 1|2|3] [--fs-globs "src/**"] [--repo <path>] [--dry-run]
```

- Creates `.hkit/bots/<slug>/` with:
  - `bot.yaml` — config: name, level, fs_globs, model pools (orchestrator, dreamer, lucid, architect)
  - `dreamer.md` — dreamer prompt (level-dependent)
  - `lucid.md` — lucid critic prompt
  - `architect.md` — architect prompt
  - `answer-key.md` — eval criteria (hidden deterministic checks + judge cascade)
- **Level 1**: single dreamer, no lucid/architect.
- **Level 2**: dreamer + lucid + architect (default).
- **Level 3**: adds recursive calibration (SPEC-H03/H04).
- **`--dry-run`**: prints file contents, writes nothing.

### 3.4 `afina dream orchestrate` — Run Dream Loop

```bash
barulho afina dream orchestrate --bot <path> [--repo <path>] [--once] [--max-iterations <n>]
```

- Runs the dream loop for a bot (SPEC-H60, `data-ml/src/hkit_data/dream.py`).
- **`--once`**: single iteration (required; no daemon mode).
- Loads bot config, runs orchestrator -> dreamer -> lucid -> architect -> eval.
- Emits OTLP spans with `TRACEPARENT`; redacted before persistence.
- Stores versions under `.hkit/bots/<slug>/versions/` (blake3 history).

### 3.5 `afina dream eval` — Evaluate Bot

```bash
barulho afina dream eval --eval <answer-key.md> --bot <slug> [--repo <path>] [--sample-size <n>]
```

- Runs fixed eval dataset against bot.
- Hidden deterministic checks + JEV/Cleff judge cascade (SPEC-H01).
- Fixed sample size before keep/drop (anti-score-gaming).
- Redacted records stored; one trace ID links event log, eval record, baseline.

### 3.6 `afina curate --bots` — Bot Governance

```bash
barulho afina curate --bots [--repo <path>] [--json]
barulho afina curate --approve-bots [--repo <path>]  # owner only
```

- **Report drift**: compares `.hkit/bots/*/bot.yaml` + prompt files vs `.storage/bots_baseline.json`.
- Outputs: added/removed/modified bots, prompt drift (blake3 diff).
- **`--approve-bots`**: updates `.storage/bots_baseline.json` with current state (owner-gated; `HG-BOTS-UNAPPROVED` deny if not owner).

### 3.7 `afina evolve --once` — Self-Improvement Cycle

```bash
barulho afina evolve --once [--repo <path>] [--model <model>] [--output-dir <path>]
```

- Runs **one** self-improvement cycle (SPEC-H60, `harness/self_improve.py`):
  1. **Eval**: runs harness eval pipeline on recent runs.
  2. **Diagnose**: classifies findings as project-config vs core-defect.
  3. **Propose**: generates shadow/A-B proposals for project config; redacted core issue drafts for core defects.
  4. **A/B**: runs proposals in shadow mode (SPEC-H38).
  5. **Draft**: writes redacted core issue to `.storage/harness/improvements/` (opt-in).
- **No daemon**, **no auto-merge**, **owner approval required** for promotion.
- Model loaded from `.harness/config.yaml` `self_improvement.model`.

### 3.8 `afina doctor` / `afina status`

```bash
barulho afina doctor [--repo <path>] [--json]
barulho afina status [--repo <path>] [--json]
```

- `doctor`: validates `.harness/config.yaml`, checks pack versions, verifies `barulho` binary, checks adapter installs.
- `status`: shows active config, detected stacks, installed bots, last evolution run, baseline status.

## 4. Alias & Deprecation Mapping

| Old Command | New Command | Alias Period |
|-------------|-------------|--------------|
| `hkit init` | `barulho afina init` | 1 milestone |
| `hkit attach` | `barulho afina attach` | 1 milestone |
| `hkit dream bootstrap` | `barulho afina dream bootstrap` | 1 milestone |
| `hkit dream orchestrate` | `barulho afina dream orchestrate` | 1 milestone |
| `hkit dream eval` | `barulho afina dream eval` | 1 milestone |
| `hkit curate --bots` | `barulho afina curate --bots` | 1 milestone |
| `hkit curate --approve-bots` | `barulho afina curate --approve-bots` | 1 milestone |
| `hkit self-improve-once` (mise task) | `barulho afina evolve --once` | 1 milestone |

Implementation: old commands become thin wrappers printing deprecation notice and delegating.

## 5. Integration with Clave (R5)

- `afina init/attach` can import provider keys from `~/.pi/agent/auth.json` and `~/.opencode/auth.json` via `clave import` (read-only).
- Keys stored in clave vault (macOS Keychain or encrypted file); **never in `.env` files**.
- `afina doctor` verifies clave vault accessibility.
- Secret-leak gates (`HG-SECRET-ARGV`, `HG-LAYER-API-SECRET-LEAK`) enforced during bootstrap.

## 6. Verification

### Grep-based AC
```bash
# Old command entry points only in alias shims
grep -r "fn main" crates/barulho-cli/src/main.rs | grep -v "afina"
# Should show only the clap subcommand dispatch for afina + deprecated wrappers
```

### REAL Verification AC
```bash
# Build
cargo build -p barulho-cli

# Bootstrap dry-run
./target/debug/barulho afina init --dry-run --repo . --profile local
# Prints proposed config, exits 0

# Dream bootstrap dry-run
./target/debug/barulho afina dream bootstrap --name test-bot --dry-run --repo .
# Prints 5 file contents, exits 0

# Doctor
./target/debug/barulho afina doctor --repo . --json
# Valid JSON output with health status

# Full verify
./target/debug/barulho verify --diff --ratchet --layer all --repo .
# Passes

# Alias
./target/debug/hkit afina init --dry-run --repo .
# Works via symlink
```

## 7. Dependencies & Priority

Per `VISION_AND_MVP.md` roadmap:
- **R1 (cavaco)** → **R5 (clave MVP)** → **R2 (baixo)** → **R3 (barulho)** → **R4 (afina)**
- R4 depends on R3 (barulho binary exists) and R5 (clave for secrets in bootstrap).
- R4 is the last rename spec; consolidates existing fragmented commands.

## 8. Tasks (for implementation phase)

| Task | Deliverable | ACs |
|------|-------------|-----|
| T01 | Add `afina` subcommand to `barulho-cli` clap structure | AC-1..AC-7 |
| T02 | Implement `afina init` (conversational + detection) | AC-1 |
| T03 | Implement `afina attach` (detect + diff + confirm) | AC-2 |
| T04 | Implement `afina dream bootstrap|orchestrate|eval` (migrate from `hkit dream*`) | AC-3, AC-4, AC-5 |
| T05 | Implement `afina curate --bots|--approve-bots` (migrate from `hkit curate`) | AC-6 |
| T06 | Implement `afina evolve --once` (migrate from `self_improve.py`) | AC-7 |
| T07 | Implement `afina doctor|status` | AC-8 |
| T08 | Add deprecated wrappers for old commands | AC-9 |
| T09 | Update skills: `dream_loop`, `bootstrap_dream_loop` -> reference `afina dream` | AC-8 |
| T10 | REAL verification + full test suite | AC-10 |

## 9. Non-Goals

- No daemon mode for dream/evolve (`--once` only).
- No auto-merge of core changes.
- No web UI for bootstrap (CLI only).
- No R1, R2, R3, R5 implementation.
