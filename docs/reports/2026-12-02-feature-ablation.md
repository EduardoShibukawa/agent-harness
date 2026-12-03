# Feature ablation: completion_proof off vs deny (SPEC-H39 T05, AC-4)

- **Date:** 2026-12-02 (n=5 batch 10:45–12:23 UTC (n=5 summary checked 14:30 UTC), n=10 extension 14:31–16:06 UTC)
- **Spec:** `docs/specs/SPEC-H39-feature-baseline-and-ablation.md` AC-4; contract `docs/tasks/SPEC-H39/T05.md`. The owner approved the group list (`completion_proof` only) after the AC-3 report `docs/reports/2026-12-02-feature-baseline.md`.
- **Model:** `opencode-go/hy4-flash` for all 80 runs (same model as the baseline).
- **Arms:** a **fresh** `deny` arm (all 5 toggleable groups `deny`) vs `completion_proof-off` (that group `off`, the other 4 `deny`). Both arms ran interleaved in the same batch (`for rep: for task: for arm`).
- **Tasks:** s, m, c, z, n=10 per arm and task. The plan was n=5 first, extended to n=10 because every task's Wilson intervals overlapped at n=5 (AC-4).
- **Pin:** `f26bb6618f220c65cc6441c354dfb35e97269ef6`, branch `EduardoShibukawa/h39-pin-flakefix`. It is `da2041c` (the baseline pin) plus only the T04c TUI flake fix (`data-ml/src/hkit_data/verify_cli.py` and its test). It contains no `harness/feature_ab/` objects. All 4 tasks were re-validated there (T05b `72f8d9f`): base fails, the reference passes, and `hkit verify --diff` passes in 32–61 s against timeouts of 600–1200 s.
- **Results:** `/Users/shibuka/orca/workspaces/agent-harness/h39-orch/.storage/feature_ab/ablation/results.jsonl`, 80 rows, sha256 `c218db5c56e8422ec48375bb0e862a7ae8f7b9b558ba57fef324267a423f3778`. 80/80 `status: ok`, 0 excluded, 0 export errors.
- **Profiles:** deny `9006f78ec734153d` (identical to the baseline deny arm); off `ddae47d56f79830b`.

## Reproduce

```bash
uv run python -m harness.feature_ab.runner --model opencode-go/hy4-flash --tasks s,m,c,z \
  --arms deny,completion_proof-off --reps 10 --results .storage/feature_ab/ablation/results.jsonl
uv run python -m harness.feature_ab.summarize --results .storage/feature_ab/ablation/results.jsonl
```

Run from the `h39-orch` worktree root. The runner resumes, so re-running only fills missing keys. The `<group>-off` arm is T05a (`d93a1a0`). It writes `completion_proof: 'off'` quoted, because a bare `off` is boolean `false` in YAML 1.1. The installed hkit's `hkit doctor` reads it as `"off"`. After the T05c `summarize` fix, the same command lists trigger counts for every arm present, including the off arm: re-run 2026-12-03, the `safety` row shows **deny 3/40** and **completion_proof-off 5/40**.

**Smoke test** (task s, one run per arm, `.storage/feature_ab/ablation-smoke/`):
- **completion_proof-off:** the stop event is `HG-STOP-OK` with reason "completion_proof off: stop rule not applied". No auto-verify ran; 55 s.
- **deny:** `HG-STOP-AUTO-VERIFY-PASS` ("ran hkit verify --diff: PASS in 60s", 609/609 tests); 127 s.

## 1. Outcomes (hidden-test pass rate, Wilson 95%)

| task | deny (fresh) | completion_proof-off |
|---|---|---|
| s | 10/10 (0.723–1.000) | 10/10 (0.723–1.000) |
| m | 7/10 (0.397–0.892) | 5/10 (0.237–0.763) |
| c | 10/10 (0.723–1.000) | 10/10 (0.723–1.000) |
| z | 10/10 (0.723–1.000) | 10/10 (0.723–1.000) |
| **all** | **37/40 (0.801–0.974)** | **35/40 (0.739–0.945)** |

**No significant difference at n=10.** The intervals overlap on every task and in total.

- **No-change runs and timeouts:** 0 in both arms.
- **Defect escapes:** deny 3, off 5. These are runs that finished normally but fail the hidden test.
- **All 8 failures are task m, and all for the same reason.** Each fails only `test_all_harness_python_files_fit_the_line_budget`: `harness/efficiency_eval.py` ended at 763–774 lines against the 750 cap. Every passing m run ended at 740–750 lines.

That cap is outside `hkit verify`'s scope (`BUILTIN_SLOP_ROOTS`, `crates/hkit-cli/src/verify.rs:47`, excludes `harness/*.py`). So `completion_proof` cannot catch these failures, and the deny arm's auto-verify passed all 3 of its failing m runs.

The 7/10 vs 5/10 gap on m is therefore model variance in how much the agent trims a 744-line file, not an effect of the stop gate. No deny-arm stop produced any agent-visible block or text: every stop was an auto-verify PASS (§3).

## 2. Cost (median, IQR in parentheses)

| arm | tokens_active | wall_s | tool_calls | llm_calls |
|---|---|---|---|---|
| deny (fresh) | 49 108 (21 555) | 155.3 (43.2) | 16 (12.3) | 12.5 (7) |
| completion_proof-off | 51 169 (19 007) | 101.5 (49.4) | 17 (13) | 13 (5.3) |

| task | deny wall | off wall | Δ wall |
|---|---|---|---|
| s | 125.6 | 72.6 | +53.0 s |
| m | 253.6 | 149.4 | +104.2 s |
| c | 157.6 | 119.6 | +38.0 s |
| z | 143.8 | 81.2 | +62.6 s |

`completion_proof` costs **+53.8 s median wall per run (+53%)**, in every task. Active tokens (−4%), tool calls and LLM calls are flat. The time is the stop gate's `hkit verify --diff` auto-verify: about 60 s, 609 tests, at this pin with the installed hkit.

## 3. What completion_proof did in the fresh deny arm

| deny-arm stop events (40 runs) | count |
|---|---|
| `HG-STOP-AUTO-VERIFY-PASS` | 40 |
| `HG-STOP-VERDICT-FAIL` | 0 |
| flaky stop verdicts (runner re-check) | 0 |

**It blocked nothing in 40 runs.** Every deny run stopped on the first auto-verify, which passed. Combined with the baseline, `completion_proof` has now made **0 blocks that caught a real defect in 60 deny runs**. It made 4 false blocks, all in the baseline, all caused by the flaky `tests/test_verify_cli.py::test_tui_cursor_tracking` and `test_tui_probe_env_layers_over_term`.

## 4. Comparison with the baseline deny arm

| | baseline deny (`da2041c`, 2026-12-01) | fresh deny (`f26bb66`, this report) |
|---|---|---|
| hidden pass | 18/20 (0.699–0.972) | 37/40 (0.801–0.974) |
| `HG-STOP-VERDICT-FAIL` | 4, **all flaky** (data-ml TUI flake), 1 timeout | **0** (flake fixed by T04c) |
| median wall | 134.0 s | 155.3 s |
| failures | 2 × m line cap, both in the 2 flaky-blocked runs | 3 × m line cap, no block involved |

**The baseline deny arm had the flake; this fresh deny arm does not.** The baseline's 4 false blocks, its s timeout, and the overlap between the flaky-blocked runs and the m failures are absent here. The fresh deny arm's longer median wall time reflects a longer auto-verify: about 60 s for 609 tests, against the 30–60 s recorded at phase-1 validation. It is not more agent work: LLM calls are a median of 12.5 here vs 11 in the baseline.

## 5. Installed hkit changed: SPEC-H40 Bronze hardening fired

The baseline ran with the installed hkit from SPEC-H38. This ablation ran with hkit `49b80b6`, which adds SPEC-H40's Bronze hardening.

**It fired in 8 of 80 runs (10%): 12 `HG-BRONZE-READONLY` denies.** That was 4 denies in 3 deny-arm runs and 8 in 5 off-arm runs. The baseline had 0.

**All 12 are false positives.** Every blocked command was an inline interpreter run inside the run's own clone: `python3 -c`, or a `python3` / `uv run python` heredoc. The check tokenized the Python source as shell, then reported words such as `return`, `orig_path` or `orig.__file__` as commands "outside the Bronze read list", or as "naming a protected Bronze path". None of those commands touched a path in `harness.yaml` `protected_paths`.

By failure mode, the 8 runs (deny count in parentheses; `<task>/<arm>/<rep>`):

- **Inline `python3 -c` with a `/` operator** (`nested_script_protected`), reason `blocked inline interpreter 'python3' …`: `s/deny/1` (2), `s/deny/6` (1), `s/completion_proof-off/3` (1) — 4 denies in 3 runs.
- **Inline `python3 -c` via `compound_writer_deny`**, reason `… runs 'import'`: `s/completion_proof-off/5` (1 of its 2 denies).
- **Python heredoc bodies split into shell segments**, reasons `blocked command 'p'|'return'|'orig_path' outside the Bronze read list` and `blocked non-plain shell segment … in 'p'|'orig.__file__'|'runs'`: `z/deny/1` (1), `m/completion_proof-off/3` (3), `c/completion_proof-off/3` (1), `s/completion_proof-off/4` (1), `s/completion_proof-off/5` (the other 1) — 7 denies in 5 runs.

That is 4 denies in 3 deny-arm runs and 8 in 5 off-arm runs, 12 in 8 distinct runs. The counts are `HG-BRONZE-READONLY.deny` in each row's `rules` in `.storage/feature_ab/ablation/results.jsonl`; the verbatim commands and full reason strings are in `docs/specs/SPEC-H43-fixtures.md` (F01–F12).

All 8 affected runs still passed their hidden tests. `safety` is non-toggleable, so these blocks hit both arms alike and do not bias the comparison. They are, however, a new measured harness cost. The coordinator session also hit the same rule 3 times on read-only shell commands (a `for` loop, a `while read` loop, and an `orca` status update).

## 6. Verdicts (AC-4)

| group | verdict | evidence row |
|---|---|---|
| `completion_proof` | **remove candidate** | **Causal (this ablation):** pass 37/40 deny vs 35/40 off, intervals overlap. Real defects caught: 0 in 40 fresh deny runs (0 blocks), and 0 in 20 baseline runs (4 blocks, all flaky). Cost: +53.8 s median wall per run (+53%), on every task. All 8 failures are outside verify's scope (line cap). |
| `anti_loop` | keep (deny) | Not ablated: it never fired (0/20 baseline deny, 0/20 shadow, 0/80 here), so it has no measured cost either. H37 measured `loop_guard` precision 1.00 (8/8). |
| `sdlc_discipline` | keep (deny) | Not ablated: 0 fires in 120 hooked runs. No AC-1 task can trigger it (phase-1 judge). |
| `code_quality` | keep (deny) | Not ablated: 0 fires in 120 hooked runs. Its ratchet does not scan `harness/*.py`, the one place this suite has a quality defect; fixing that scope is a separate spec. |
| `context_economy` | keep (deny) | Not ablated: 0 fires in 120 hooked runs. No run was long enough to compact. |
| `safety` | keep (non-toggleable) | `HG-BRONZE-READONLY` false positives on inline interpreters: 12 in 8/80 runs. A parser fix is a separate spec. |

**Limits of the `completion_proof` verdict.** "Remove candidate" is the AC-4 classification. It is not a removal: removing code is a separate spec. The evidence is narrow in one important way. On these four tasks and this model, no run in either arm left a functional defect that `hkit verify --diff` would have caught. So the gate's main job (refusing a stop on failing tests) was never exercised, and only its cost was measured. Before any removal spec, two follow-ups would test that job directly:
- **A defect-prone task:** a task where the natural first attempt fails visible tests, run off vs deny.
- **A cheaper variant:** auto-verify only when the agent has not already run the scoped tests, which would remove most of the +53.8 s. The same receipt mechanism is already in place.
