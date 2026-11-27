# harness/ — eval pipeline, self-improvement and delivery tooling

Python and JS tooling around `hkit`; the core gates live in `crates/` and `data-ml/`.
Every task runs through `mise` (no Makefile); see `mise.toml`.

## What is here

| Path | What it is |
|---|---|
| `eval.py`, `eval_fixtures.py`, `golden/`, `queries/`, `report/` | Eval pipeline over OTLP/JSON traces (`mise run eval-pipeline`, `mise run ci-gate`). |
| `efficiency_eval.py` | Efficiency ratchet over offline runs (`mise run eval-efficiency`). |
| `self_improve.py`, `propose.py`, `ab_test.py`, `promote.py` | One self-improvement cycle, `--once` only (`mise run self-improve-once`). |
| `scripts/` | `orchestrate.py` (+ `orchestrate_parse.py`, `orchestrate_dispatch.py`, exec-loaded: multi-worker wave plans), `reflect.py` (feedback ledger + hotspot gate), `retry_worker.py`, `ui_snapshot.py`, `check_ui_verdict.py`. |
| `agent-catalogs/` | Orca agent session catalogs (`mise run test-catalogs`). |
| `otelcol/` | Collector config rendered by `mise run otelcol`. |
| `skills/`, `agent-settings.json` | Legacy skill descriptors and hook wiring from the product era; the installed skills come from the root `skills/` via `hkit install-user`. |
| `governance/` | Historical `GOV-001..005` records and `feedback_ledger.jsonl` (read by `reflect.py check`). |
| `tests/` | The harness's own tests; the root `uv run pytest -q` (`mise run test-harness`) runs them. |

The alti product snapshot and its harness scripts (`statechart.py`, `ui_smoke*.py`, `verify.py`,
Langfuse evals, `harness.mk`) were retired in SPEC-H21.
