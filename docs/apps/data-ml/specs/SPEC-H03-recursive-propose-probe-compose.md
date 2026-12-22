---
type: Spec
id: SPEC-H03
title: Offline Recursive Harness Optimization (Propose -> Probe -> Compose)
description: Specification for the opt-in hkit-harness2 plugin in data-ml/ running offline Propose(INV, DOM) -> Probe -> Compose in disposable git worktrees with base-locked verification, sandboxed HOME skills, explicit hkit run wrap tracing, and KEEP_BASE on ties.
rag_index: false
tags: [spec, harness2, self-improvement, propose, probe, compose, worktree, opt-in]
related:
  - docs/INDEX.md
  - docs/architecture/ARQ-H01-adaptive-harness-vision.md
  - docs/specs/SPEC-H02-editable-surface-and-evidence.md
  - docs/specs/SPEC-H04-experience-library-and-periodic-calibration.md
  - specs/hkit-revamp-composition.md
  - data-ml/src/hkit_data/dream.py
updated: 2026-11-25T18:55:00Z
delivery: implemented-unverified
---

# SPEC-H03 — Offline Recursive Harness Optimization (`Propose -> Probe -> Compose`)

> **Stage:** `E3` of [ARQ-H01](../../../architecture/ARQ-H01-adaptive-harness-vision.md)  
> **Depends On:** `SPEC-H02` (`surface.py` & `evidence.py`). Decoupled from `SPEC-H01` Judge calibration (`KEEP_BASE` resolves ties deterministically in `E3`).

---

## 1. Problem & Motivation

[harness/ab_test.py](../../../../harness/ab_test.py) tests prompt-only `build_spec_modifier` strings over `DEFAULT_SAMPLE_TASKS` (`worktree="alti-mvp1"` is an Orca workspace name, not a `git worktree`), ignores `config` candidates, and overlaps with `hkit-dream` and `reflect`. `SPEC-H03` replaces that prompt-prepend stub with `data-ml/src/hkit_data/recursion.py` (`hkit-harness2`) running offline, opt-in `Propose -> Probe -> Compose` in disposable `git worktree add --detach` checkouts.

---

## 2. Opt-In Configuration (`.hkit/harness2.yaml` & `schemas/harness2_config.schema.json`)

Absent `.hkit/harness2.yaml` (or when `enabled: false`), `hkit-harness2` exits `0` immediately (`$0.00`). Validated fail-closed (`exit 2`) via `schemas/harness2_config.schema.json` (`additionalProperties: false`):

```yaml
version: 1
enabled: false                      # Strict opt-in
mode: "parallel"                    # "parallel" | "sequential"
k: 1                                # Default k=1
editable_surface: ["skills_agent_guidance", "templates", "routing_worker_patch"]
always_on_max: 4000                 # Char cap for worker_brief.md
max_skill_lines: 200
max_cases_per_cycle: 3
max_tokens_per_cycle: 600000        # Mandatory token cap (free models report $0!)
max_usd_per_cycle: 5.0              # Secondary USD cap (abort if unknown USD on paid tier)
probe_timeout_sec: 600
triggers:
  top_n_pain: 3                     # Rank Gold by pain_score DESC (integer > 0)
  min_pain_score: 5                 # Integer Gold threshold; 0 disables floor (uses top_n_pain)
  include_failed_dogfood: true
```

---

## 3. Loop Execution Contract

### 3.1 Task Selection
Select up to `max_cases_per_cycle` painful/failed tasks by **ranking Gold `session_signals.parquet` by `pain_score DESC`** (integer `> 0` in `medallion.py:121`, fixing the `pain_score >= 0.3` pattern noted in `dream.py:88`, which is tracked separately) or from configured regression fixtures, building `context/` via `SPEC-H02`.

### 3.2 Write-Isolated Orthogonal Propose (`INV` + `DOM`) + `KEEP_BASE`
1. **Proposer `INV`:** proposes `templates/worker_brief.md` process/tool edits, field-level `routing_patch.yaml` (worker pools only, within `prefer_providers`), and optional advisory `proposed_verify_rules.yaml`.
2. **Proposer `DOM`:** proposes edits to `skills/orchestrate/SKILL.md` and `skills/reflect/SKILL.md` (`skills/{review,verify,release}` are read-only).
3. **Write-Isolation:** proposers write **only** under `.storage/harness/cycles/<cycle_id>/versions/<label>/`, validated by `SPEC-H02` `validate_tree` (1 retry). Every edit cites a `run_id` + trajectory moment; `KEEP_BASE` is first-class.

### 3.3 Disposable Git Worktree Probe (Base-Locked & Sandboxed)
1. Create `git worktree add --detach` in `.storage/harness/worktrees/<cycle_id>/<label>` with guaranteed `try/finally` `git worktree remove --force` teardown. Use per-label Cargo target dirs under a shared `sccache` (or run Probes sequentially if sharing `CARGO_TARGET_DIR`) plus a shared `uv` cache to avoid lock thrashing and stay under `probe_timeout_sec: 600`.
2. **Degrau-0 Adapter Parity, Skill & Baseline Materialization (Without Rebuilding Rust):**
   - Generate `.storage/slop-baseline.json` in the worktree by running `hkit verify --update-ratchet` on `<base_sha>` (or copying a verified clean parent `.storage/slop-baseline.json`).
   - Apply `routing_patch.yaml` field-level onto the worktree's copy of `base` `harness.yaml`.
   - Attach Degrau-0 repo adapters (`hkit attach --repo <worktree>`) so `.claude/settings.local.json` and `.opencode/plugins/hkit.ts` are active in the detached worktree.
   - Create an external sandbox `$HOME` **outside** the worktree at `.storage/harness/sandboxes/<cycle_id>/<label>/` (excluded from `context/` rendering and immune to worktree untracked checks, copying only provider auth read-only). Run `HOME=<sandbox_home> HKIT_BREW_BIN_DIR=<sandbox_home>/brew-bin hkit install-user` to install user-level adapters (`~/.config/opencode/plugins/hkit.ts`, `~/.gemini/config/hooks.json`, etc.) and shims strictly inside `<sandbox_home>` without touching `/opt/homebrew/bin` (`agent_shim.rs:13,109-121`), and **last** overwrite `<sandbox_home>/.{config/opencode,claude,gemini/config}/skills/hkit-<name>/SKILL.md` with candidate `skills/{orchestrate,reflect}/SKILL.md` so `DOM` edits take effect without rebuilding `hkit-cli` or mutating global `$HOME`.
   - Record a **pre-rollout snapshot commit** (`git add -A && git commit -m "probe: pre-rollout snapshot"`) on the detached worktree `HEAD` (while `.storage/` remains gitignored), **plus** record `blake3` hashes of the gitignored attached repo adapters (`.claude/settings.local.json`, `.opencode/plugins/hkit.ts`, `.pi/extensions/hkit.ts`) and sandbox `$HOME` adapter files so `routing_patch.yaml`, candidate edits, and hook integrity are all anchored before rollout.
3. **OTLP Tracing Exception (`hkit-revamp-composition.md:85`):** `main.rs:408-409` sets `HKIT_NO_WRAP=1` on `hkit-*` plugins. Because Probe requires `trace.otlp.json` (`active_tokens`, `loop_warned`, `compactions`), Probe invokes child agents via `hkit run wrap` with `HKIT_NO_WRAP` **unset**, `HOME=<sandbox_home>`, a fresh `ORCA_AGENT_SESSION_ID`, and **`HKIT_REPO=<worktree>`** (never `HKIT_STORAGE`, which does not exist; `.storage/` is repo-relative). Probe never invokes `hkit <plugin>` (`HKIT_DISPATCH_DEPTH <= 1`).
4. **Base-Lock Tamper Check & Verification (Solving `P0-A′`):**
   - Immediately after the Probe child exits and **before** running `hkit verify`, check **both** `git status --porcelain --untracked-files=all` **and** `git diff <snapshot>` against the protected set: `harness.yaml`, `.hkit/**`, `schemas/**`, `crates/**`, `packs/**`, `adapters/**`, `**/tests/**`, `**/test_*.py`, `**/*_test*.py`, `**/*.test.ts`, `**/conftest.py`, `**/pyproject.toml`, `mise.toml`, `Cargo.toml`, `Cargo.lock`, `.cargo/**`, `skills/{review,verify,release}/**`, and `templates/validator_rubric.md`. Also verify that the `blake3` hashes of attached repo adapters and sandbox `$HOME` adapters match their pre-rollout snapshot hashes, and that `.storage/harness/hook_events.jsonl` is non-empty on **every** rollout. If any protected file changed, any adapter hash drifted, or `hook_events.jsonl` is empty, **disqualify the rollout immediately** as tampered.
   - Restore exact `<snapshot>` state on all protected paths (`git checkout <snapshot> -- ...` and `git clean -fd -- ...`) and run `hkit verify --ratchet --layer all` (or `git reset --soft <base_sha>` when exercising `--diff` path-scoped rules, handling `docs`-only diffs without spurious `"no stack changed"` failure).

### 3.4 Compose & Deterministic Acceptance Gate (`KEEP_BASE` on Ties)
1. **Composer** reads `context/` + `context/pool/` (`harness.diff`, `rollout.md`, `verify.log`, `metrics.json`) and writes `versions/composed/` (or `KEEP_BASE`), followed by 1 confirmation Probe.
2. **Acceptance Gate:**
   - `composed` MUST pass `Degrau 0` (`base`-locked `hkit verify` + suite) whenever `base` passed, or flip a failing `base` to `PASS`.
   - **No Cost/Tier Regression:** reject if USD cost increases or any model in `routing_patch.yaml` leaves `prefer_providers` / `hkit route --free-only --format json` membership (or exceeds base tier cost in `route_cache.json`/`quota_cache.json`).
   - If both pass `Degrau 0`, `composed` wins **only** if it measurably reduces `active_tokens` or `loop_warned`/`compactions` without `slop_budget` regression; **ties resolve deterministically to `KEEP_BASE`** (decoupled from `E1`).

---

## 4. Budget & Ledger Accounting

`Ledger` tracks rollouts ($R \le 4k$), improver/composer sessions ($P \le 3k + \text{retries}$), **total `active_tokens`**, USD spend, and wall time. Exceeding `max_tokens_per_cycle` or `max_usd_per_cycle` aborts cleanly and tears down temporary worktrees.

---

## 5. Planned Files, Retires & Graduation Trigger

- **Files (`<= 5`):** `schemas/harness2_config.schema.json`, `data-ml/src/hkit_data/recursion.py` (`<= 750L`), `data-ml/src/hkit_data/worktree_probe.py` (`<= 750L`), `data-ml/pyproject.toml` (`hkit-harness2` entrypoint), `data-ml/tests/test_recursion.py`.
- **True Deletion / Retirements:** remove `build_spec_modifier` from `harness/ab_test.py` (plus dependent assertions in `harness/tests/test_self_improve.py:210-213`), and retire `harness/diagnose.py`.
- **Graduation Trigger (`E3`):**
  1. Replay tests prove `R <= 4k`, `P <= 3k + retries`, token-cap abort, Degrau-0 hooks active in Probe (`hook_events.jsonl` non-empty in worktree), external sandbox `$HOME` skill loading, `hkit run wrap` OTLP capture, untracked/tracked rollout tamper disqualification against the pre-rollout snapshot, `KEEP_BASE` on ties, and `0` leftover worktrees.
  2. Live `k=1` run on `>= 3` real pain cases completes cleanly with verified `PASS` or `KEEP_BASE`.
