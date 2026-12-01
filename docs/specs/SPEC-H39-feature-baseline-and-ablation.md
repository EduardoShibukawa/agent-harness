---
type: Spec
id: SPEC-H39
title: Feature Baseline and Ablation on Real Tasks
description: "Fix the 2026-11-30 A/B's confounds (toy tasks, n=3, no hidden oracle, Z-noharness delivered nothing), build a small real-task suite with hidden acceptance tests, run a three-arm baseline (all-deny vs all-shadow vs no-harness) at n>=5, then ablate only the feature groups that H37/H38 data flag as doubtful."
rag_index: false
tags: [spec, features, baseline, ablation, a-b, eval, measurement]
related:
  - docs/INDEX.md
  - docs/specs/SPEC-H37-feature-catalog-and-usage-signal.md
  - docs/specs/SPEC-H38-feature-toggles-shadow-mode.md
  - harness/efficiency_eval.py
  - harness/ab_test.py
  - harness/egd_probe/README.md
created: 2026-12-01T00:00:00Z
updated: 2026-12-01T00:00:00Z
horizon: V2
adrs: [ADR-H04]
status: draft
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H39 — Feature Baseline and Ablation on Real Tasks

> **Program:** phases F3+F4 of the feature-value study. **Depends on:** `SPEC-H38` merged and installed (`features:` + `features_profile` in events), `SPEC-H37` report (candidate list). **Baseline:** `main` after `SPEC-H38`.

## 1. Context — what was wrong with the last A/B

The 2026-11-30 run (`.storage/archive/2026-12-01-worktrees/wobbegong/.storage/evals/tooling-artifacts/hkit/ab-eff-quality-report.md`):
- **Toy tasks:** M and C edited a throwaway `guarded_path` bake-off copy, not real repo work.
- **No hidden oracle:** quality was "repo pytest passes", which includes ~139 base tests, so every arm "passed".
- **Z-noharness delivered nothing** (0 changed files in 3/3), so its token count is not comparable — the −41% Z win partly measures "did any work at all".
- **n=3:** the EGD probe (`harness/egd_probe/README.md`, 2026-11-30 diagnosis) showed n=3 is bimodal noise on this model.

## 2. Acceptance Criteria

- **AC-1 (Real-task suite with hidden oracles).** `harness/feature_ab/tasks/` holds 4 tasks, one per tier (S/M/C/Z), each on this repo at a pinned commit, each with: `TASK.md` (what the agent sees), `hidden_test_*.py` or `hidden_*.rs` (never visible to the agent; copied in only after the run), and `rubric.md`. At least one task must be one where a gate is *expected* to matter (e.g. a change that tempts skipping verify, or touching a protected path). Hidden tests are validated against a reference solution (pass) and the untouched base (fail) before any run.
- **AC-2 (Runner).** `harness/feature_ab/runner.py` (`<= 500L`; `efficiency_eval.py` is `744/750L` and is **imported, not grown**). Per run: fresh temp git worktree at the pinned commit, write the arm's `features:` block into `harness.yaml` (or remove the adapters for the `noharness` arm), run `opencode run --standalone` with a fixed model and timeout, then copy in and run hidden tests, collect the export **after** the run with `opencode --standalone session export`, and record `features_profile` from the run's `hook_events.jsonl`. Results append to `.storage/feature_ab/results.json` keyed by `(task, arm, rep, model)`, with resume. Before and after every batch the runner refuses to start if `opencode.real serve --service` is running (memory: non-standalone CLI contaminates live workers).
- **AC-3 (Baseline, F3).** Arms: `deny` (all groups deny = today), `shadow` (all toggleable groups shadow: same code path, the agent is never blocked, counterfactual denies logged), `noharness`. 4 tasks × 3 arms × n=5 = 60 runs on the free model (`cent-ai/deepseek-v4.1-flash-free`, then `cent-ai/hy4-flash-free`). Report: hidden-test pass rate, defect escapes, active tokens, wall time, tool calls, and from the `shadow` arm, how many times each gate *would* have fired and whether the run that ignored it then failed the hidden tests (the per-gate value signal). Medians plus spread; no claim from n<5.
- **AC-4 (Ablation, F4, gated).** After the AC-3 report, the coordinator picks at most 3 groups whose value is unclear (from the H37 candidate list + AC-3 shadow data) and gets owner approval. Each runs as a one-group-off arm vs `deny` at n=5 on the tasks where it fired. The final report gives each feature group `keep (deny)` / `downgrade (warn)` / `remove` with the evidence row that justifies it. Removing code is a separate spec.

## 3. Non-Goals

- No change to any gate's logic; arms only differ by `features:` (or no adapters).
- No paid models without owner approval.
- No Gauntlet integration (its alignment comes after F5 and uses this report as the contract).
- No edits to `efficiency_eval.py` beyond imports; no Bronze writes.

## 4. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1 (S, M tasks) | `harness/feature_ab/tasks/{s,m}/**` | — |
| T02 | AC-1 (C, Z tasks) | `harness/feature_ab/tasks/{c,z}/**` | — |
| T03 | AC-2 | `harness/feature_ab/runner.py`, `harness/tests/test_feature_ab.py` | `SPEC-H38` merged |
| T04 | AC-3 | `.storage/feature_ab/*`, `docs/reports/2026-12-xx-feature-baseline.md` | T01–T03 |
| T05 | AC-4 | `.storage/feature_ab/*`, `docs/reports/2026-12-xx-feature-ablation.md` | T04 + owner approval |

T04 and T05 are runs + analysis; Antigravity judges each report before it is accepted.

## 5. Verification (fail-closed)

`uv run ruff format --check harness/ && uv run ruff check harness/ && uv run pytest -q harness/tests/`; hidden-test validation (reference passes, base fails) logged per task; `hkit verify --diff --repo .` PASS; every number in the reports reproducible from `.storage/feature_ab/results.json` with the command the report states.

## 6. Log

- 2026-12-01: drafted by the top coordinator.
