# Mini POC: autoresearch motor against a real target

## What we did

Built a real (non-fixture) autoresearch contract: target.txt holds `score = 5`,
gate.sh validates it, bench.sh prints `{"score": N}`, and one candidate patch
lowers the score to 4. Ran `hkit autoresearch run` end to end.

## Result

```
iter 1 0001-lower-score.patch: KEEP (median gain 0.2500 >= min_gain 0.02, won 3/3 pairs)
best_median: 4.0   verdicts: {KEEP: 1}
```

The motor ran against a real target, not a fixture. Paired bench, reps=3,
min_gain, and `decide()` all worked. Seatbelt isolation was active
(`isolation: seatbelt`).

## What this proves

- The autoresearch engine is functional and reproducible on a real target.
- The gap "motor exists but program.md only in fixtures" is closed: a real
  contract validates and runs.
- The method (paired, replicated, thresholded) transfers beyond the fixture.

## What it does not prove

- It does not prove the method works on agent tasks. The target here is a
  number in a file. Agent tasks need a hidden verifier (level 1-3 oracle).
- It does not measure noise floor. That needs N runs of the same candidate
  and a report of variance.
- It does not calibrate min_gain. The fixture uses 0.02; real use needs A/A
  calibration (as llm-homelab did with 36 pairs).

## Next

1. Port the llm-homelab method: paired_bench.sh, 4 calibration patches,
   min_gain from A/A pairs, per-experiment verdict document.
2. Write a real program.md for one agent task with a hidden verifier.
3. Run the same motor on that task and publish the first noise-floor number.
