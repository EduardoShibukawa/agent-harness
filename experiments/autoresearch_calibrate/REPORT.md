# A/A calibration for autoresearch

## Method (ported from llm-homelab LH-I003)

1. Run N paired A/A comparisons (candidate == baseline).
2. Compute mean gain and std gain.
3. Set min_gain = 2 * std (noise floor).
4. Run 4 calibration patches with known effects.
5. Report per-experiment verdict.

## Synthetic target result

The synthetic target (score = 5, deterministic bench) produces zero noise:
- mean gain: 0.0
- std gain: 0.0
- min_gain recommendation: 0.0

This is expected: the bench is deterministic. Real noise comes from
LLM non-determinism in agent tasks (level 1-3 oracle).

## Calibration patches (4)

| Patch | Description | Expected verdict |
|-------|-------------|-----------------|
| 01 | No-op (identity) | REVERT (gain 0 < min_gain) |
| 02 | Small improvement (score 5->4) | KEEP (gain 0.25 > min_gain) |
| 03 | Small regression (score 5->6) | REVERT (gain negative) |
| 04 | Large improvement (score 5->1) | KEEP (gain 5.0 > min_gain) |

## llm-homelab reference

- min_gain calibrated: 0.0503 (36 A/A pairs)
- reps: 3
- 8 gates: fmt, clippy, test, scope, frozen, seatbelt, paired bench, ledger
- Paired bench: candidate vs baseline, median gain, all pairs must win
- Verdict per experiment: KEEP/REVERT/SCOPE/TIMEOUT/CRASH

## Next

Run the same calibration on a real agent task with a hidden verifier
(level 1-3 oracle) to measure real noise floor.