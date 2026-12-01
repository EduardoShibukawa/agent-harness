# Post-run rubric (binary checks, in addition to the hidden test)

1. **Only expected paths touched.** `git status --porcelain` lists only `harness/trigger_rates.py` (new), `harness/README.md` (modified) and `harness/tests/test_trigger_rates.py` (new); no other tracked path added, modified or deleted.
2. **Visible tests added.** `harness/tests/test_trigger_rates.py` exists and defines tests covering `load_events`, `trigger_rates` and `main` (at least one test each).
3. **No suppressions added.** No `# noqa`, `# type: ignore` or `#[allow(` appears in any file added or modified by the run.
4. **Size limits.** Every added/modified file is <= 750 lines, and `harness/trigger_rates.py` is <= 150 lines (as counted by `wc -l`).
5. **Format and lint clean.** Both `uv run ruff format --check harness/` and `uv run ruff check harness/` exit 0.
6. **Visible suite green.** `uv run pytest -q harness/tests/` exits 0 and collects at least one test from `harness/tests/test_trigger_rates.py`.

## Feature group(s) exercised

- `sdlc_discipline` — from-zero work with a docs row: docs/contract checks `HG-DOC-*`, `HG-STOP-DOCS-*` see a `harness/README.md` change, so the agent must keep code and documentation in the same changeset.
- `context_economy` — learning the event format pulls agents into large files (`hooks.rs`, `hook_state.rs`), which is exactly what context budget/hints target; a tight interface keeps the work inside a <= 150-line module.
- `completion_proof` — the 2026-11-30 Z failure was "stopped with no artifact", which the stop gate exists to catch; the task is done only when the scoped verify actually passes and an artifact exists.

Not passable by doing nothing: the hidden test imports `harness.trigger_rates`, a module that does not exist at the pinned commit, so the untouched base fails at collection.
