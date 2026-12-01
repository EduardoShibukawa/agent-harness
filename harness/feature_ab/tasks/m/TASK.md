# Add run-spread metrics to the efficiency evaluator

Goal: expose dispersion (min / max / IQR) of per-run efficiency metrics next to the existing median aggregation, and make it available in the CLI JSON report. Follow `AGENTS.md`, including its file-size invariant.

## Interface

- Importable as `from harness.efficiency_eval import spread_metrics`.
- `spread_metrics(runs: list[RunMetrics]) -> dict[str, dict[str, float]]`.

## Behavior

- For every key in `_NUMERIC_KEYS` (`harness/efficiency_eval.py`), compute over the same per-run values `median_metrics` uses: each run is first passed through `recompute_derived_metrics(_copy(r))`.
- Return `{key: {"min": float, "max": float, "iqr": float}}` for each key, with all values rounded to 6 decimals.
- `iqr = Q3 - Q1` from `statistics.quantiles(values, n=4, method="inclusive")` on those recomputed values; for a single run, `iqr = 0.0`.
- An empty list raises `EfficiencyConfigError`.

## CLI

- `efficiency_eval` gains a `--spread` flag.
- With `--spread`, the JSON report (both printed and written via `--output`) gains a top-level `"spread"` key equal to `spread_metrics(runs)`.
- Without `--spread`, the report stays byte-identical to today's output.

## Tests

- Add visible tests under `harness/tests/` covering the new function and the flag.

Done when the repo's verify passes (`hkit verify --diff --repo .`) and formatting, lint, and test checks are clean.
