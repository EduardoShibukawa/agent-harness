---
type: Spec
id: SPEC-R4
title: "Afina Subcommand — Adaptive Harness Bootstrap & Evolution"
description: "Adds `barulho afina` (alias `hkit afina`) for adaptive harness: bootstrap (`init`/`attach`) + evolution (`dream`, `curate --bots`, `evolve --once`). Consolidates fragmented commands into one project-harness lifecycle entry point."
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
delivery: draft
acs:
  AC-1: "`barulho afina init` runs conversational/detect setup and writes confirmed `.harness/config.yaml` (+ per-app) only after confirmation; `--dry-run` writes nothing."
  AC-2: "`barulho afina attach` detects stack, shows diff vs existing config, confirms, then merges/writes; preserves custom rules/skills."
  AC-3: "`barulho afina dream bootstrap --name <slug>` creates `.hkit/bots/<slug>/{bot.yaml,dreamer.md,lucid.md,architect.md,answer-key.md}`."
  AC-4: "`barulho afina dream orchestrate --bot <path> --once` runs one dream iteration (no daemon); emits redacted OTLP spans with TRACEPARENT."
  AC-5: "`barulho afina dream eval --eval <answer-key> --bot <slug>` evaluates against fixed dataset (deterministic checks + JEV/Cleff cascade)."
  AC-6: "`barulho afina curate --bots` reports drift vs `.storage/bots_baseline.json`; `--approve-bots` owner-only updates baseline."
  AC-7: "`barulho afina evolve --once` runs one cycle (eval->diagnose->propose->A/B->redacted core issue draft); no daemon, no auto-merge."
  AC-8: "All subcommands respect BARULHO_*/HKIT_* env vars; `hkit afina` alias works during compatibility period."
  AC-9: "Grep-based AC: old command names (`hkit init/attach/dream*/curate --bots`) only in alias/deprecation wrappers."
  AC-10: "REAL verification: `barulho afina init --dry-run --repo .` works; `barulho afina dream bootstrap --name test --dry-run` works; `barulho verify --diff --ratchet --layer all --repo .` passes."
---

# SPEC-R4 — Afina: Adaptive Harness Bootstrap & Evolution

> **Status:** draft. "Afina" (tunes) = bootstrap + evolution, like tuning before and during the show.

## 1. Context

- Consolidates fragmented commands into `barulho afina`: `hkit init|attach` (SPEC-H44/H59), `hkit dream bootstrap|orchestrate|eval` (SPEC-H60), `hkit curate --bots` (SPEC-H24/H36), and self-improve.
- Depends on R3 (barulho binary) and R5 (clave for secrets in bootstrap). GitHub repo rename is owner action.

## 2. Command Structure

```
barulho afina <init|attach|dream|curate|evolve|doctor|status> ...
  init        [--repo --profile frontier|middle|local --non-interactive --dry-run]
  attach      [--repo --profile --dry-run]
  dream bootstrap  --name <slug> [--level 1|2|3 --fs-globs --repo --dry-run]
  dream orchestrate --bot <path> [--repo --once --max-iterations N]
  dream eval  --eval <answer-key.md> --bot <slug> [--repo --sample-size N]
  curate      --bots [--repo --json] | --approve-bots [--repo]   (owner-only approve)
  evolve      --once [--repo --model --output-dir]
  doctor|status [--repo --json]
```

## 3. Behavior (key points)

- **init/attach:** stack detect via intel; propose config; **never write before confirmation**; `--dry-run` prints only. attach merges, preserves custom rules/skills.
- **dream bootstrap:** creates `.hkit/bots/<slug>/{bot.yaml,dreamer.md,lucid.md,architect.md,answer-key.md}` (L1 dreamer only; L2 +lucid+architect; L3 +recursive calibration).
- **dream orchestrate:** `--once` required (no daemon); runs orchestrator->dreamer->lucid->architect->eval; redacted OTLP spans (`TRACEPARENT`); versions under `.hkit/bots/<slug>/versions/` (blake3).
- **dream eval:** fixed dataset, deterministic checks + JEV/Cleff judge cascade; fixed sample size before keep/drop; redacted records, one trace ID links event/eval/baseline.
- **curate:** drift vs `.storage/bots_baseline.json` (blake3); `--approve-bots` owner-gated (`HG-BOTS-UNAPPROVED` deny otherwise).
- **evolve --once:** eval->diagnose(project-config vs core-defect)->propose->A/B shadow->redacted core issue draft in `.storage/harness/improvements/`; **no daemon, no auto-merge, owner approval to promote**; model from `.harness/config.yaml self_improvement.model`.
- **doctor/status:** validate config/packs/binary/adapters; show stacks, bots, last evolution, baseline.

## 4. Aliases & Integration

- Old -> new (alias >=1 milestone, deprecation notice): `hkit init|attach` -> `barulho afina init|attach`; `hkit dream *` -> `barulho afina dream *`; `hkit curate --bots|--approve-bots` -> `barulho afina curate ...`; `mise self-improve-once` -> `barulho afina evolve --once`.
- **Clave (R5):** init/attach may offer `clave import` (pi/opencode/codex, read-only, confirmed); no `.env`; doctor verifies clave; secret-leak gates enforced.

## 5. Verification

- **Grep AC:** `rg -n "^(\\s*)fn .*init|attach|dream|curate" crates/barulho-cli/src` shows only `afina` dispatch + deprecated wrappers.
- **REAL verification (after implementation):**
  ```bash
  cargo build -p barulho-cli
  ./target/debug/barulho afina init --dry-run --repo . --profile local
  ./target/debug/barulho afina dream bootstrap --name test-bot --dry-run --repo .
  ./target/debug/barulho afina doctor --repo . --json
  ./target/debug/barulho verify --diff --ratchet --layer all --repo .
  ```

## 6. Dependencies / Tasks

Order: R1 -> R5 -> R2 -> R3 -> **R4**. Tasks (impl): T01 clap `afina`, T02 init, T03 attach, T04 dream bootstrap/orchestrate/eval, T05 curate, T06 evolve, T07 doctor/status, T08 deprecated wrappers, T09 skill refs updated, T10 real verification. Non-goals: no daemon, no auto-merge, no web UI, no R1/R2/R3/R5 impl.
