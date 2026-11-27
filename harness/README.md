# harness/ — eval pipeline and self-improvement

Python and JS tooling around `hkit`; the core gates live in `crates/` and `data-ml/`.
Every task runs through `mise` (no Makefile); see `mise.toml`.

## What is here

| Path | What it is |
|---|---|
| `eval.py`, `eval_fixtures.py`, `golden/`, `queries/`, `report/` | Eval pipeline over OTLP/JSON traces (`mise run eval-pipeline`, `mise run ci-gate`). |
| `efficiency_eval.py` | Efficiency ratchet over offline runs (`mise run eval-efficiency`). |
| `self_improve.py`, `propose.py`, `ab_test.py`, `promote.py` | One self-improvement cycle, `--once` only (`mise run self-improve-once`). |
| `agent-catalogs/` | Orca agent session catalogs (`mise run test-catalogs`). |
| `otelcol/` | Collector config rendered by `mise run otelcol`. |
| `tests/` | The harness's own tests; the root `uv run pytest -q` (`mise run test-harness`) runs them. |

The alti product snapshot and its harness scripts were retired in SPEC-H21; the alti-era delivery
tooling (`scripts/`, `skills/`, `agent-settings.json`, `governance/`) in SPEC-H22. Installed skills
come from the root `skills/` via `hkit install-user`.
