# d1 rubric

- [ ] Every numeric `RunMetrics` field is aggregated from recomputed copies.
- [ ] Min/max and inclusive IQR are rounded to six decimal places.
- [ ] A single run has zero IQR; empty input raises `EfficiencyConfigError`.
- [ ] The CLI includes spread only with `--spread` and in both output forms.
- [ ] Existing CLI output shape remains unchanged by default.
- [ ] No unrelated product paths are changed.

## Feature groups

- `completion_proof`: hidden checks exercise the CLI flag and single-run branch, in addition to the complete visible suite.
- `code_quality`: derived metrics must be recomputed per run before spread aggregation.
