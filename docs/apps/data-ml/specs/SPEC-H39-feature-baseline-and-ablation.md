---
type: Spec
id: SPEC-H39
title: Feature Baseline and Ablation on Real Tasks
description: "Fix the 2026-11-30 A/B's confounds (toy tasks, n=3, no hidden oracle, hkit still active in noharness, Z-noharness delivered nothing), build a small real-task suite with hidden acceptance tests, run a three-arm baseline (deny vs all-shadow vs true no-harness) at n>=5 on one model, then attribute causal value only through gated one-group-off ablations."
rag_index: false
tags: [spec, features, baseline, ablation, a-b, eval, measurement]
related:
  - docs/INDEX.md
  - docs/specs/SPEC-H37-feature-catalog-and-usage-signal.md
  - docs/specs/SPEC-H38-feature-toggles-shadow-mode.md
  - harness/efficiency_eval.py
  - harness/egd_probe/runner.py
created: 2026-12-01T00:00:00Z
updated: 2026-12-01T00:00:00Z
horizon: V2
adrs: [ADR-H04]
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H39 — Feature Baseline and Ablation on Real Tasks

> **Program:** phases F3+F4 of the feature-value study. **Depends on:** `SPEC-H38` merged and installed (`features:` off/shadow/deny + `features_profile` in events), `SPEC-H37` report (candidate list). T01/T02 (task suite) do not depend on H38 and may start early. **Baseline:** `main` after `SPEC-H38`.

## 1. Context — what was wrong with the last A/B

The 2026-11-30 run (`.storage/archive/2026-12-01-worktrees/wobbegong/.storage/evals/tooling-artifacts/hkit/ab-eff-quality-report.md`):
- **Toy tasks:** M and C edited a throwaway `guarded_path` bake-off copy, not real repo work.
- **No hidden oracle:** quality was "repo pytest passes", which includes ~139 base tests, so every arm "passed".
- **`noharness` was not hook-free:** `hkit install-user` puts `~/.config/opencode/plugins/hkit.ts` (`crates/hkit-cli/src/user_adapters.rs:25`), which activates whenever `findHarnessRoot` (`adapters/opencode_plugin.ts:6-14`) finds `harness.yaml`. `eff-z-noharness-001` logged 117 hook events ending in `HG-STOP-AUTO-VERIFY-PASS`.
- **Z-noharness delivered nothing** (0 changed files in 3/3), so its token count is not comparable.
- **n=3:** the EGD probe (`harness/egd_probe/README.md`, 2026-11-30 diagnosis) showed n=3 is bimodal noise on this model.

## 2. Acceptance Criteria

- **AC-1 (Real-task suite with hidden oracles).** `harness/feature_ab/tasks/` holds 4 tasks, one per tier (S/M/C/Z), each on this repo at a pinned commit, each with: `TASK.md` (what the agent sees), `hidden_test_*.py` or `hidden_*.rs` (never visible to the agent; copied in only after the run), and `rubric.md`. Each task names the **toggleable** group(s) it is expected to exercise (e.g. a change that tempts finishing without verify → `completion_proof`; a repetitive edit loop → `anti_loop`). No task targets a `safety` rule (it cannot differ between arms). Hidden tests are validated against a reference solution (pass) and the untouched base (fail), and the reference solution's wall time under the repo's scoped verify commands is recorded and must fit the run timeout with ≥ 2× margin.
- **AC-2 (Runner).** `harness/feature_ab/runner.py` (`<= 500L`; `efficiency_eval.py` is `744/750L` and is **imported, not grown**). Per run: a fresh **isolated clone** at the pinned commit — never a `git worktree` of this repo, which shares every ref and object, so an agent could `git show` the hidden tests on another branch. Use `git clone --no-local --single-branch --branch <tmp-branch-at-pin>` (or `git archive` + `git init`), and assert that no path under `harness/feature_ab/` is reachable from any ref in the clone; the agent environment follows the same recipe as `harness/egd_probe/runner.py:235-259` (`opencode.real`, `HKIT_NO_WRAP=1`, `HKIT_*`/`ORCA_*` scrub, `PWD=workdir`), **inlined** as one ~10-line builder in `feature_ab/runner.py` (those lines live inside `_run_agent` and `runner.py:28-35` has import-time side effects, so they are not importable). `harness.yaml` is **never removed** (`crates/hkit-core/src/config.rs:414` `include_str!`s it, so deleting it breaks `cargo test`): `deny`/`shadow` arms only set its `features:` block; the `noharness` arm runs opencode with an isolated `XDG_CONFIG_HOME` (a copy of the user opencode config **without** `plugins/hkit.ts`) and removes any repo-local `.opencode/plugins/`. The runner asserts `.storage/harness/hook_events.jsonl` is absent after a `noharness` run and fails the run otherwise. Then copy in and run hidden tests, collect the export **after** the run with `opencode --standalone session export`, and record `features_profile` from the run's events (`"noharness"` when there are none). Results are one JSON object per line in `.storage/feature_ab/results.jsonl` keyed by `(task, arm, rep, model)`, with resume. The runner refuses to start a batch while `opencode.real serve --service` runs (check with `ps -axo pid,command | grep '[o]pencode\.real serve --service'`).
- **AC-3 (Baseline, F3).** Arms: `deny` (all groups deny = today), `shadow` (all toggleable groups shadow), `noharness`. One fixed model for the **whole** batch: **`opencode-go/hy4-flash`** (owner decision 2026-12-01: the OpenCode Go subscription quota may be used; it is the same model as `hy4-flash-free`, which validated the AC-1 tasks and ran the 2026-11-30 A/B, so results stay comparable, and it does not compete with the daily free pools). Probe it with one call at batch start; if it stops answering mid-batch, pause and resume on the same model — never mix models in one table. An optional replication on `opencode-go/qwen3.8-flash` goes in a separate table. The `deny` arm watches for flaky stop-gate verdicts (a cold-cache `hkit verify` FAIL that passes on rerun was seen during phase 1): every deny-arm `HG-STOP-VERDICT-FAIL` is re-checked offline against the final tree and flagged `flaky` if it passes, and flaky counts are reported. 4 tasks × 3 arms × n=5 = 60 runs. Report: hidden-test pass rate **with Wilson 95% intervals**, defect escapes, active tokens, wall time, tool calls, as medians plus spread. The `shadow` arm is used **only** for (a) per-gate trigger rates under zero blocking and (b) zero-blocking cost; it is **not** used to claim causal value per gate (gates co-fire and weak runs both trip gates and fail tests). Its stop-surface counterfactuals are `shadow_basis: "receipt_only"` (no auto-verify in shadow, `SPEC-H38` §2.3), and the report says so.
- **AC-4 (Ablation, F4, gated).** Causal value per group comes only from here. After the AC-3 report, the coordinator picks at most 3 groups whose value is unclear (from the H37 candidate list + AC-3 trigger rates) and gets owner approval. Each runs as a one-group-`off` arm vs `deny` at n=5 on the tasks where that group fired, expanded to n≥10 when the Wilson intervals overlap. The final report gives each feature group `keep (deny)` / `remove candidate` with the evidence row that justifies it. Removing code is a separate spec.

## 3. Non-Goals

- No change to any gate's logic; arms only differ by the `features:` block, or (for `noharness`) by an isolated opencode config without the hkit plugin.
- No per-token paid models for measurement; the OpenCode Go subscription is approved (AC-3). A second model only as a separate, optional table.
- No Gauntlet integration (its alignment comes after F5 and uses this report as the contract).
- No edits to `efficiency_eval.py` or `harness/egd_probe/runner.py` beyond what importing needs; no Bronze writes.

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

`uv run ruff format --check harness/ && uv run ruff check harness/ && uv run pytest -q harness/tests/`; hidden-test validation (reference passes, base fails, wall-time margin) logged per task; `hkit verify --diff --repo .` PASS; every number in the reports reproducible from `.storage/feature_ab/results.jsonl` with the command the report states.

## 6. Log

- 2026-12-01: drafted by the top coordinator.
- 2026-12-01: Antigravity review r1 FAIL (2 P0, 2 P1; `.storage/handoff/spec-h37-h39-review-r1.md`). Applied: `noharness` removes `harness.yaml` and asserts no hook events, reuse of the egd_probe env scrub, `shadow` limited to trigger rates and zero-blocking cost, causal value only from AC-4 ablations, one model, Wilson intervals and n≥10 on overlap, `"noharness"` profile, toggleable-only task targets, wall-time margin, `.jsonl` results. `warn` removed to match H38 r1.
- 2026-12-01: Antigravity review r2 FAIL (1 P0, 1 P1). Applied: keep `harness.yaml` (it is `include_str!`ed by `config.rs:414`) and isolate `XDG_CONFIG_HOME` without the hkit plugin for `noharness`; inline the env builder instead of importing it. Narrow → no r3 (memory `spec-review-loop-cap`).
- 2026-12-01: phase 2 (T02b/T03/T03b) consolidated into this branch: tasks re-pinned to `da2041c` with re-validation; `runner.py` (isolated `--no-local` clone at the pin + ref leak assert, arm `features:` block, `noharness` via isolated `XDG_CONFIG_HOME`, hidden tests, export metrics, `results.jsonl` resume, serve refusal, flaky stop-verdict re-check) and `summarize.py` (Wilson/IQR, trigger rates). `uv run pytest -q harness/tests/` 170 passed.
- 2026-12-01: phase 1 (T01/T02) delivered on `EduardoShibukawa/h39-orch` @ `8d6c0e8` (tasks pinned at `d0bd20d`). Findings folded into AC-2/AC-3: isolated clone instead of worktree (hidden-test leakage via shared refs), model chosen by probe at batch start (free pools exhausted), flaky stop-verdict re-check. Noted for the H37 report: `HG-RATCHET-FILE-LINES` never scans `harness/*.py` (`crates/hkit-cli/src/verify.rs:47`, `BUILTIN_SLOP_ROOTS`).
- 2026-12-11: AC-1..AC-4 citados em `harness/tests/test_feature_ab.py` (suite de
  quatro tarefas com oráculo oculto, clone isolado do runner, relatórios de
  baseline e ablação); status `active`.
