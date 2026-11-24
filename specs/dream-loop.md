# SPEC: Dream Loop Self-Improving Agent System

> Complementary spec: [`self-improvement.md`](self-improvement.md) covers the
> Python eval-driven loop (diagnose → propose → A/B test → promote) that consumes
> the telemetry this Rust-native Dream Loop emits. See also
> [`dream-loop-observability.md`](dream-loop-observability.md) for the metrics/traces.
>
> **Status (2026-11 audit):** the Cent AI executor overrides (dreamer/architect,
> plus bulk_coder/fast_scout in `harness.yaml`) now use `cent-ai/hy4-flash-free`;
> the module line budget is `<= 750L`.

## Overview
Implement the complete Dream Trilogy (dreamer → lucid → architect) self-improving agent loop as a native `hkit` feature, using only free models:
- **Orchestrator**: Nemotron 3 Ultra free (OpenRouter) — plans and coordinates
- **Executor (dreamer/architect)**: Cent AI hy4-flash-free — fast, cheap generation
- **Evaluator (lucid)**: Gemini 1.5 Pro free (OpenRouter) — large context, good eval

## Architecture Components

### 1. Bootstrap Command (`hkit bootstrap dream-loop`)
Creates `.hkit/bots/<slug>/` with:
- `bot.yaml` — full config (dreamer/lucid/architect/loop)
- `dreamer.md` — generator prompt template
- `lucid.md` — verifier prompt template (READ-ONLY)
- `architect.md` — coach prompt template (1-change)
- `answer-key.md` — eval dataset template
- `versions/` — history directory

### 2. Orchestrate Command (`hkit orchestrate --bot <path>`)
Runs the loop:
1. Spawns 3 Orca worktrees (ws-dreamer, ws-lucid, ws-architect)
2. **dreamer** (Cent AI) generates output.md from dreamer.md
3. **lucid** (Gemini) evaluates output.md vs answer-key.md → verdict.json
4. If fail: **architect** (Cent AI) writes versions/v{N+1}-dreamer.md
5. Level 2: pauses for human approval → promotes candidate
6. Repeats until pass or max_iters=10

### 3. Mining Command (`hkit mine eval-cases`)
Reads Gold telemetry → extracts (input, output) pairs → labels by pain_score → TUI review → appends to answer-key.md

### 4. Verify Command (`hkit verify --eval`)
Runs dreamer on all answer-key inputs → compares with expected → emits verdict.json

## Files to Create/Modify

### New Files
| File | Purpose | Lines |
|------|---------|-------|
| `crates/hkit-cli/src/bootstrap.rs` | Bootstrap command implementation | ≤750 |
| `crates/hkit-cli/src/orchestrate_bot.rs` | Orchestrate bot loop runner | ≤750 |
| `crates/hkit-cli/src/mine.rs` | Mine eval cases from Gold | ≤750 |
| `crates/hkit-cli/src/verify_eval.rs` | Verify against answer key | ≤750 |
| `schemas/bot_config.schema.json` | Validate bot.yaml | ≤100 |
| `schemas/eval_dataset.schema.json` | Validate answer-key.md | ≤100 |

### Modified Files
| File | Change |
|------|--------|
| `crates/hkit-cli/src/main.rs` | Add Bootstrap/Orchestrate commands (DONE) |
| `harness.yaml` | Add dreamer/lucid/architect/orchestrator pools (DONE) |
| `roles.json` | Add dreamer/lucid/architect roles (DONE) |
| `skills/dream_loop/SKILL.md` | Skill doc (DONE) |
| `skills/bootstrap_dream_loop/SKILL.md` | Skill doc (DONE) |

## Task Breakdown (Disjoint Slices)

### Slice 1: Bootstrap Implementation
**Owner**: `crates/hkit-cli/src/bootstrap.rs`
**Paths**: `bootstrap.rs`, `schemas/bot_config.schema.json`
**Forbidden**: `orchestrate_bot.rs`, `mine.rs`, `verify_eval.rs`, `main.rs` (except imports)

### Slice 2: Orchestrate Bot Runner
**Owner**: `crates/hkit-cli/src/orchestrate_bot.rs`
**Paths**: `orchestrate_bot.rs`, uses `run.rs` worktree logic
**Forbidden**: `bootstrap.rs`, `mine.rs`, `verify_eval.rs`

### Slice 3: Mine Eval Cases
**Owner**: `crates/hkit-cli/src/mine.rs`
**Paths**: `mine.rs`, `data-ml/verify_eval.py` (Python miner)
**Forbidden**: `bootstrap.rs`, `orchestrate_bot.rs`, `verify_eval.rs`

### Slice 4: Verify Eval
**Owner**: `crates/hkit-cli/src/verify_eval.rs`
**Paths**: `verify_eval.rs`, `schemas/eval_dataset.schema.json`
**Forbidden**: `bootstrap.rs`, `orchestrate_bot.rs`, `mine.rs`

## Pool Assignments (Free Only)

| Role | Pool | Model (Free) | Provider |
|------|------|--------------|----------|
| Orchestrator | `orchestrator` | `nvidia/nemotron-3-ultra-550b-a55b:free` | OpenRouter |
| Dreamer | `dreamer` | `hy4-flash-free` | Cent AI |
| Lucid | `lucid` | `google/gemini-1.5-pro` | OpenRouter |
| Architect | `architect` | `hy4-flash-free` | Cent AI |

## Acceptance Criteria

1. `hkit bootstrap dream-loop --name test-bot --level 2 --fs-globs "src/**"` creates 5 files + versions/
2. `hkit orchestrate --bot .hkit/bots/test-bot --repo .` runs 1 full iteration (dreamer→lucid→architect)
3. Level 2 pauses for human approval before promote
4. `hkit mine eval-cases --bot test-bot --repo .` extracts cases from Gold
5. `hkit verify --eval answer-key.md --bot test-bot --repo .` runs eval and emits verdict.json
6. All commands pass `cargo fmt --check && cargo clippy -- -D warnings && cargo test`
7. Python code passes `ruff format --check && ruff check && pytest -q`