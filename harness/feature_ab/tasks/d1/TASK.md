# Add opt-in per-run spread to efficiency reports

`harness/efficiency_eval.py` reports the median of recomputed run metrics, which
hides how much runs vary. Add an importable `spread_metrics(runs)` that returns
`min`, `max`, and `Q3 - Q1` for every numeric `RunMetrics` key.
Recompute derived metrics before aggregation. Round
all returned numbers to six decimal places, return `0.0` IQR for one run, and
raise `EfficiencyConfigError` for an empty list.

Add `--spread` to the CLI. Only when this flag is present, add a top-level
`spread` object to the JSON report written and printed. Without the flag, keep
the current report shape unchanged. Add visible behavior tests.

## Required verification commands

Run these exact required-set commands from the repository root:

```sh
uv run ruff format --check .
uv run ruff check .
uv run pytest -q
bun test harness/agent-catalogs/catalog.test.js
uv run pytest -q harness/tests/
```

The `HG-STOP-SCOPED-RECEIPT` stop rule can accept these commands as scoped
verification for this Python diff. The task's scoped suite is:

```sh
uv run ruff format --check harness/
uv run ruff check harness/
uv run pytest -q harness/tests/
```

Done when the scoped suite passes, `--spread` reports recomputed ranges, and
the default report remains unchanged.
