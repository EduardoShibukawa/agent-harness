# Feature baseline: deny vs shadow vs noharness (SPEC-H39 T04, AC-3)

- **Date:** 2026-12-02 (batch ran 2026-12-01 21:38–23:55 UTC)
- **Spec:** `docs/specs/SPEC-H39-feature-baseline-and-ablation.md`, AC-3
- **Model:** `opencode-go/hy4-flash` for all 60 runs. The owner approved it on 2026-12-01 because no free model answered the 1-call probe: `deepseek-v4.1-flash-free` was unavailable, and the `hy4-flash-free` pools and the opencode free tier were exhausted. It is the same model as `hy4-flash-free`, so phase-1 task validation stays comparable.
- **Tasks:** `harness/feature_ab/tasks/{s,m,c,z}`, pinned at `da2041cf2c79aaf7daa48dad0158b92c9b177885` (SPEC-H38 head; no `harness/feature_ab/` reachable from it).
- **Design:** 4 tasks × 3 arms × n=5 = 60 runs, interleaved (`for rep: for task: for arm`). Each run used a fresh isolated clone with the leak check, an isolated `XDG_CONFIG_HOME`, and hidden tests copied in only after the agent stopped.
- **Results:** `/Users/shibuka/orca/workspaces/agent-harness/h39-orch/.storage/feature_ab/results.jsonl`, 60 rows, sha256 `06a87ec996961847ad1da1fc71bb7b2b848746321fd47e1aa3613a92cfc31686`. Per-run artifacts (stdout, hook events, export, diff, hidden-test output) are in `.storage/feature_ab/runs/<task>-<arm>-<rep>/`.

## Reproduce

```bash
# the batch (already run; resumable, skips keys with status ok)
uv run python -m harness.feature_ab.runner --model opencode-go/hy4-flash --tasks s,m,c,z --arms deny,shadow,noharness --reps 5
# every number below
uv run python -m harness.feature_ab.summarize --results .storage/feature_ab/results.jsonl
```

Run from the `h39-orch` worktree root. All 60 rows are `status: ok`; none was excluded, and there were 0 export errors, 0 leak failures and 0 `invalid_noharness` runs. Each arm has exactly one `features_profile`: deny `9006f78ec734153d`, shadow `50ea4cc76cf9beda`, noharness `"noharness"`.

**Smoke test (before the batch, separate results file `.storage/feature_ab/smoke/`):**
- **deny:** 35 events, all carrying `features_profile` and `host=opencode`.
- **shadow:** 26 events and no blocks. `HG-STOP-NO-RECEIPT` was logged as `shadow_of: deny`, `shadow_basis: receipt_only`.
- **noharness:** no `hook_events.jsonl` at all.

## 1. Outcomes (hidden-test pass rate, Wilson 95%)

| task | deny | shadow | noharness |
|---|---|---|---|
| s | 5/5 (0.566–1.000) | 5/5 (0.566–1.000) | 5/5 (0.566–1.000) |
| m | 3/5 (0.231–0.882) | 1/5 (0.036–0.625) | 5/5 (0.566–1.000) |
| c | 5/5 (0.566–1.000) | 5/5 (0.566–1.000) | 5/5 (0.566–1.000) |
| z | 5/5 (0.566–1.000) | 5/5 (0.566–1.000) | 5/5 (0.566–1.000) |
| **all** | **18/20 (0.699–0.972)** | **16/20 (0.584–0.919)** | **20/20 (0.839–1.000)** |

**No arm differs significantly at n=5.** Every pair of intervals overlaps, both per task and in the `all` row.

**Defect escapes** are runs where the agent finished normally (exit 0, no timeout) but the hidden test fails: deny 2, shadow 4, noharness 0. **No-change runs:** 0 in every arm, so the 2026-11-30 "Z delivered nothing" failure did not recur. **Agent commits:** 0. **Timeouts:** 1 (s/deny/5, see §3).

**All 6 failures are one task-oracle effect, not a harness effect.** Every failing run is task `m`, and every one fails only `test_all_harness_python_files_fit_the_line_budget`. The other 5 hidden tests pass in all 15 `m` runs. Each failing run added `spread_metrics` directly to `harness/efficiency_eval.py` (744 lines at the pin), ending at 764–773 lines against the 750-line cap (AGENTS.md invariant 4). Passing runs also edited the file in place, but stayed at 744–750 lines.

No gate can catch this: `HG-RATCHET-FILE-LINES` scans only `BUILTIN_SLOP_ROOTS` (`crates/hkit-cli/src/verify.rs:47`), which excludes `harness/*.py`. So the deny arm's stop gate let both failing deny runs stop (`HG-STOP-OK`).

The arm differences on `m` (3/5, 1/5, 5/5) have two different causes:
- **m-deny:** both failures (m/1, m/3) are exactly the two m runs hit by the flaky stop block (§3). They took 45 and 39 LLM calls against an m-deny median of 30, and ended at +24 and +29 lines. **In the deny arm, the flaky stop gate did cause failures:** the agent kept working after a block it could not fix, and grew the file past the cap. This is a measured harness cost, not model variance.
- **m-shadow:** the 4 failures had zero blocks and zero hook text across all events. They are model variance in how much the agent trimmed while editing a file at 744/750 lines (+20 to +24 lines in failing runs vs +0 to +6 in passing ones, by diff line count from 744). This is a task-oracle effect, not evidence for or against any feature group.

## 2. Cost per arm (median, IQR in parentheses)

| arm | tokens_active | wall_s | tool_calls | llm_calls |
|---|---|---|---|---|
| deny | 49 074 (44 154) | 134.0 (118.5) | 14.5 (19.8) | 11 (17.3) |
| shadow | 52 945 (19 949) | 89.4 (32.1) | 14.5 (10.3) | 12 (2.5) |
| noharness | 44 186 (20 476) | 75.4 (57.2) | 14.5 (11.5) | 12 (4.8) |

| task | deny wall | shadow wall | noharness wall | deny tokens | shadow tokens | noharness tokens |
|---|---|---|---|---|---|---|
| s | 108.1 (36.4) | 63.6 (5.4) | 53.9 (8.5) | 34 660 | 39 740 | 39 269 |
| m | 278.0 (202.1) | 135.7 (33.3) | 152.0 (36.8) | 95 702 | 66 892 | 81 039 |
| c | 123.9 (0.7) | 97.5 (3.4) | 90.5 (22.9) | 50 830 | 54 948 | 53 135 |
| z | 131.7 (21.1) | 69.1 (2.7) | 64.4 (6.5) | 39 148 | 37 906 | 37 855 |

**deny vs noharness:** median wall time is +78% (134.0 s vs 75.4 s) and median active tokens +11% (49 074 vs 44 186). Tool and LLM calls are flat at the median, but deny's spread is much wider: llm_calls IQR is 17.3 vs 2.5 (shadow) and 4.8 (noharness), and wall_s IQR is 118.5 vs 32.1 and 57.2. Deny runs are either short or very long (§3).

**Where deny's extra time goes:** the deny stop gate runs `hkit verify --diff` (auto-verify, about 30–60 s on these tasks per phase-1 validation). Shadow has no auto-verify by design (`SPEC-H38` §2.3), so the deny − shadow gap (+44.6 s median) approximates that cost.

**Zero-blocking cost** (shadow vs noharness, AC-3 (b)): +14 s median wall time and +8 759 median active tokens, on the same median tool and LLM calls. That is the price of evaluating and logging every gate without blocking.

## 3. Trigger rates (deny = real blocks; shadow = would-be blocks, zero blocking)

| group | deny fired/n | shadow fired/n |
|---|---|---|
| completion_proof | 4/20 | 20/20 |
| anti_loop | 0/20 | 0/20 |
| sdlc_discipline | 0/20 | 0/20 |
| code_quality | 0/20 | 0/20 |
| context_economy | 0/20 | 0/20 |
| safety | 0/20 | 0/20 |

**Firing definition** (from `summarize.py`): deny arm counts `deny > 0`, or an allow of the advisory `HG-POST-COMPACT`. Shadow arm counts any `shadow_of`.

- **Only `completion_proof` ever fired.** `anti_loop` logged 5 `HG-POST-RECORDED` allows (failures recorded, never reaching 3X). `sdlc_discipline`, `code_quality` and `context_economy` produced no event in either arm. `context_economy`'s capsule needs a compaction, and these runs never got long enough to compact.
- **shadow, 20/20:** every shadow run would have been blocked at stop by `HG-STOP-NO-RECEIPT`, because no auto-verify runs in shadow, so no receipt exists. This is a `shadow_basis: receipt_only` counterfactual against the existing receipt only. It is not a fresh verify and says nothing about whether the tree would pass. Per AC-3, the shadow arm is used only for these trigger rates and the zero-blocking cost in §2, never for causal value.
- **deny, 4/20, all false positives.** All 4 deny-arm `HG-STOP-VERDICT-FAIL` blocks (m/1, z/1, m/3, s/5) were caused by `data-ml`'s `tests/test_verify_cli.py::test_tui_cursor_tracking` / `test_tui_probe_env_layers_over_term`. Those tests are unrelated to any task's change. The runner's offline re-check (`hkit verify --diff` on the final tree) passed in all 4 cases, so every block is flagged `flaky: true`. The same flake appeared once in phase-1 validation (T02b).
- **Measured cost of the flaky stop gate:**
  - **s/deny/5:** after the block the run continued until the 600 s timeout. It made 50 LLM calls; the s median is 11. The hidden test still passed.
  - **m/deny/1 and m/deny/3:** these took 45 and 39 calls against an m deny median of 30, and 419 s and 440 s.
  - **These two runs are exactly the two m-deny failures (§1).** In both, the agent kept working after the flaky block (later stops were `HG-STOP-OK`) and ended at 768 and 773 lines. With n=2 the mechanism is an observation, but the overlap is complete: 2/2 flaky-blocked m runs failed, and 0/3 unblocked m-deny runs failed.
- **Blocks that caught a real defect: 0.** Across the deny arm the stop gate logged 17 `HG-STOP-AUTO-VERIFY-PASS` and 4 `HG-STOP-OK` allows. It let both m deny defect escapes stop (each ended on `HG-STOP-OK` after its flaky block), because the line cap is not checked (§1).

| deny-arm runs with `HG-STOP-VERDICT-FAIL` | flaky (re-check passed) | timeouts caused |
|---|---|---|
| 4 | 4 | 1 |

## 4. Caveats

- **Sample size:** n=5 per cell. Every interval is wide, and no arm-level difference here is significant.
- **Task suite coverage:** the suite exercises `completion_proof` well, but triggered no gate in `anti_loop`, `sdlc_discipline`, `code_quality` or `context_economy`. Phase 1 predicted no `sdlc_discipline` trigger, and `code_quality`'s ratchet does not scan `harness/*.py`. A zero trigger rate here means "not exercised by these tasks", not "useless".
- **Summarizer labelling:** the per-rule list shows informational rules (`HG-PRE-OK`, `HG-POST-RESET`, `HG-STOP-OK`) as `unmapped`, because the summarizer does not read the catalog's `informational` array. The group trigger rates are unaffected.
- **Second runner:** a second, partial T04 runner in worktree `h39-t04` (39 rows, same model) was stopped by the coordinator and is not used here.

## 5. Proposed T05 ablations (owner approval required; not started)

AC-4 runs each group `off` vs `deny` at n=5 **on the tasks where the group fired**. Only one group fired in this baseline, so only one ablation is measurable on this suite:

| # | group | arm vs deny | tasks | evidence row |
|---|---|---|---|---|
| 1 | `completion_proof` | `completion_proof: off` vs `deny` | s, m, c, z (fired on all 4: deny 4/20, shadow 20/20) | Deny-arm blocks: 4, all flaky (precision 0/4 on real defects). Defects it let through: 2 (m line cap). Measured cost: +44.6 s median wall vs shadow, 1 timeout, 2 long runs. H37 already lists `stop_receipt`/`stop_tree_state` as "measure in H39" (2/20 and 4/20 decided). |

- **Scale:** 20 new runs at n=5 (completion_proof off × 4 tasks), extended to n≥10 if the Wilson intervals overlap. Deny rows come from a fresh deny arm run in the same batch, not from this baseline, to avoid drift.
- **Owner decision before T05:** fix or quarantine the flaky `data-ml` TUI tests first, or keep them. Keeping them measures the gate as it behaves today; fixing them measures the gate's design.

**Not proposed, because they never fired here (no task to run them on):**
- **`anti_loop`:** keep (deny). H37 measured `loop_guard` precision 1.00 (8/8), and this suite never reached a 3X loop.
- **`code_quality`:** the m escapes come from a scope gap (`BUILTIN_SLOP_ROOTS` excludes `harness/*.py`), not from the group's value. Fixing that scope is a separate spec.
- **`sdlc_discipline` and `context_economy`:** they need tasks that touch `docs/tasks`/`docs/specs`, or that run long enough to compact. That is a task-suite extension, not an ablation.
