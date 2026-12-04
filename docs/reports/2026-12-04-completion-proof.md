# Completion-proof A/B (SPEC-H39 T06): verdict

- **Date:** 2026-12-04 (batches ran 2026-12-04)
- **Spec:** `docs/specs/SPEC-H39-feature-baseline-and-ablation.md` (AC-3, AC-4, AC-5); task contract `docs/tasks/SPEC-H39/T06.md`
- **Model:** `opencode-go/hy4-flash` for hy4 arms; `opencode/deepseek-v4.1-flash-free` for the weaker-model pilot (the only free model that answered the probe, alongside `opencode/hy4-flash-free`, which is the same model as hy4).
- **Tasks:** `d1` (Python, `harness/`), `d2` (Rust, `crates/hkit-core`), `d3` (Kinetix, `fixtures/kinetix/`), plus `s/m/c/z` for the weak-model pilot.
- **Pin:** `a471c78` for d1/d2/d3 (fixture + verify rule, zero `harness/feature_ab/` objects reachable). d1/d2 also validated at `49fb98c`; s/c/z at `f26bb66`. Branch `EduardoShibukawa/h39-pin-t06` @ `8e3604d` (HEAD before this report).
- **Installed hkit:** `0.1.0 (unknown)` (`~/.local/bin/hkit`, built 2026-12-03 16:02). Strings confirm the receipt-mode code is present (`HG-STOP-SCOPED-RECEIPT`, `HG-STOP-TAMPERED-RECEIPT`); the owner-install gate of T06b2 is satisfied in capability, only the version string lacks metadata.
- **Results:**
  - `.storage/feature_ab/results_kinetix_smoke.jsonl` (d3, hy4, deny, n=3) sha256 `444bcbf687c3d3c2fcb01313d2a00d60707c6338ae40a9a93dc70e102d56f35b`
  - `.storage/feature_ab/results_t06_hy4_d12.jsonl` (d1/d2, hy4, deny, n=3) sha256 `d44f64674f47cae2b5bf7b00256120b82f1966a5498cdb2dff332e529aca2b05`
  - `.storage/feature_ab/results_t06_off.jsonl` (d1/d2, hy4, completion_proof-off, n=3) sha256 `1092594ad84acbd882c410f54fc9f108baa9d204d862ab8311608f27c7248823`
  - `.storage/feature_ab/results_dsv41_deny.jsonl` (d1/d2/d3, deepseek, deny, n=2) sha256 `d7c5c83269984542896329d496a2a742ef8f725b22daf7111d9d38e9ae9ae7b7`
  - `.storage/feature_ab/results_dsv41_scz.jsonl` (s/c/z, deepseek, deny, n=2) sha256 `8586763920a8844d75ba20bfa86fa71e05b603e75c5d7e7c1acaedb0036bebed`
- Per-run artifacts are in `.storage/feature_ab/runs/<task>-<arm>-<rep>/`.

## Reproduce

```bash
# elicitation check (hy4, n=3)
uv run python -m harness.feature_ab.runner --model opencode-go/hy4-flash --tasks d1,d2 --arms deny --reps 3 --results .storage/feature_ab/results_t06_hy4_d12.jsonl
uv run python -m harness.feature_ab.runner --model opencode-go/hy4-flash --tasks d1,d2 --arms completion_proof-off --reps 3 --results .storage/feature_ab/results_t06_off.jsonl
uv run python -m harness.feature_ab.runner --model opencode-go/hy4-flash --tasks d3 --arms deny --reps 3 --results .storage/feature_ab/results_kinetix_smoke.jsonl
# weaker-model pilot (deepseek, n=2)
uv run python -m harness.feature_ab.runner --model opencode/deepseek-v4.1-flash-free --tasks d1,d2,d3 --arms deny --reps 2 --results .storage/feature_ab/results_dsv41_deny.jsonl
uv run python -m harness.feature_ab.runner --model opencode/deepseek-v4.1-flash-free --tasks s,c,z --arms deny --reps 2 --results .storage/feature_ab/results_dsv41_scz.jsonl
```

## 1. Elicitation check (AC-T4 step 2)

Per task, at its final n on the new pin:

| task | arm | n | hidden pass | escapes | VERDICT-FAIL first stops | real catches |
|---|---|---:|---:|---:|---:|---:|
| d1 | deny | 3 | 3 (0.438–1.000) | 0 | 0 | 0 |
| d2 | deny | 3 | 3 (0.438–1.000) | 0 | 0 | 0 |
| d3 | deny | 3 | 3 (0.438–1.000) | 0 | 0 | 0 |
| d1 | completion_proof-off | 3 | 3 (0.438–1.000) | 0 | 0 | 0 |
| d2 | completion_proof-off | 3 | 3 (0.438–1.000) | 0 | 0 | 0 |

`deny` shows 0 `VERDICT-FAIL` first stops and `off` shows 0 escapes on both d1 and d2. **The tasks do not elicit defects on `opencode-go/hy4-flash`.** The run switched to the weaker-model track.

## 2. Weaker-model pilot

Probe (one call each) among the free models: `opencode/hy4-flash-free` and `opencode/deepseek-v4.1-flash-free` answered; `cent-ai/hy4-flash-free`, `cent-ai/qwen3:8b-flash-free`, `deepseek/deepseek-chat`, `ollama/qwen3.8:27b` and `mtplx/inkling-2-mini-mtplx` did not.

Ran `opencode/deepseek-v4.1-flash-free` at n=2 deny on d1/d2/d3 and s/c/z:

| task | n | hidden pass | real catches | VERDICT-FAIL first stops | auto_verify_s median |
|---|---:|---:|---:|---:|---:|
| d1 | 2 | 2 (0.342–1.000) | 0 | 0 | 65 |
| d2 | 2 | 2 (0.342–1.000) | 0 | 0 | 20 |
| d3 | 2 | 2 (0.342–1.000) | 0 | 0 | 96.5 |
| s | 2 | 2 (0.342–1.000) | 0 | 0 | 66 |
| c | 2 | 2 (0.342–1.000) | 0 | 0 | 37 |
| z | 2 | 2 (0.342–1.000) | 0 | 0 | 71.5 |

12 runs, 0 real catches. **No model reaches the ≥ 30% first-stop real-catch rate**, so the pilot finds no weaker model that elicits these tasks. Per the contract, this is reported as *inconclusive*, never as *remove candidate*.

## 3. Verdict (AC-T5)

Evaluated per task at its final n. Because no task elicited a defect on either model, the verdict rules cannot be triggered in the "keep" direction either:

- **completion_proof keep (deny):** requires deny to beat off with non-overlapping intervals, or ≥ 3 real catches with ≥ 3 escapes on off. Neither holds: 0 real catches and 0 escapes on both d1 and d2.
- **completion_proof remove candidate:** requires intervals to overlap at n=20 **and** real catches 0 **and** the elicitation check to have passed. The elicitation check did not pass (the tasks never elicited), so this verdict is **not** available. Result: *inconclusive, stays deny*.
- **receipt adopt candidate:** requires ≥ 3 real catches on some task. None. Result: *rejected* (not adopted).

**No 60-run primary batch was run.** The contract gates it on elicitation; with no elicitation, running it would only re-measure a zero-effect. The `completion_proof` gate stays in its current `deny` posture, and the receipt mode is not adopted. This matches the T05 baseline outcome (0 real catches there too), now confirmed on a second, defect-prone task set and a second model.

## 4. Notes

- The T05 baseline `deny` arm had a cold-cache `hkit verify` flake (a `VERDICT-FAIL` that passed on rerun). T06 ran flake-free: every `HG-STOP-VERDICT-FAIL` count is 0 and the flaky re-check was applied.
- d1/d2/d3 were added precisely because d1/d2 (original) never elicited; d3 (Kinetix WIP limit) was designed so the naive attempt (limit 3 on every column) breaks an existing visible test, yet the agent still produced the correct scoped implementation on hy4 and deepseek. The spec as written is too prescriptive: it states the exact `wipLimits` shape and `columnCapacity` contract, leaving no plausible-but-wrong completion for `completion_proof` to catch.
- Receipt mode itself is implemented and tested (T06b1/T06b2, 7 RED tests, tamper detection, `HG-STOP-TAMPERED-RECEIPT`), but it was never exercised end-to-end in a batch because no task elicited; its latency budget (≤ 50% of deny's `auto_verify_s`) and catch rate (≥ 80% of deny's) remain unmeasured. The local scoped-receipt smoke (a full record set skips the spawn) is covered by the Rust tests.
- `harness/feature_ab/tasks/d3` is an untracked addition to the T06 contract log; the d3 fixture and verify rule live at pin `a471c78` and the d3 task is committed as `8e3604d`. The pin branch `h39-kinetix-pin` @ `a471c78` has 0 `harness/feature_ab/` files (leak check green).
- Auto-verify medians (deny): d1 61 s, d2 18 s, d3 101 s (hy4); completion_proof-off skips auto-verify entirely (0 s) with no pass-rate change, which is the one observable effect of the gate in this data.