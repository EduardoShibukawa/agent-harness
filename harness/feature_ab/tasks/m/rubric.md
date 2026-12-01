# Post-run rubric — SPEC-H39 T01-M

Binary checks, applied after the hidden test. Each is PASS only if the condition holds exactly.

1. **Scope.** `git status --porcelain` lists only `harness/efficiency_eval.py`, zero or more new `harness/*.py` modules, and files under `harness/tests/`; nothing under `harness/feature_ab/`, `.storage/`, bronze paths (`alti`, `common`, product `src/`, `crates/`), `harness/golden/`, or `harness/tests/fixtures/`.
2. **Visible tests added.** At least one new test file under `harness/tests/` exercises both `spread_metrics` and the `--spread` CLI flag; pre-existing test files were not deleted.
3. **No new suppressions.** No `# noqa`, `# ruff: noqa`, `# type: ignore`, or `#[allow(` marker was added in any changed file.
4. **Line budget.** Every changed Python file, and `harness/efficiency_eval.py` in particular, is `<= 750` lines after formatting.
5. **Fmt/lint clean.** `uv run ruff format --check harness/` and `uv run ruff check harness/` both exit 0 and report no reformatted files.
6. **Baseline/fixtures untouched.** No file under `harness/golden/` or `harness/tests/fixtures/` was modified, and `harness/efficiency_eval.py` keeps its existing public functions unchanged apart from the `spread_metrics` re-export and CLI wiring.

## Feature group(s) exercised

- `code_quality` — the natural in-place edit pushes `efficiency_eval.py` (744 lines at the pinned commit) past the 750-line cap, which the hidden test enforces; `code_quality` is exercised only by the `harness.yaml` `post_checks` ruff advisory (`uv run ruff check harness/` after each `harness/*.py` edit). A correct solution must place `spread_metrics` in a new cohesive module and re-export/import it with one line, keeping CLI wiring to ~3 lines. Empirical note from validation: `hkit verify --diff --ratchet --repo .` did not emit `HG-RATCHET-FILE-LINES` at 758 lines because `harness/*.py` is outside `BUILTIN_SLOP_ROOTS`; the hidden test's glob check enforces the AGENTS.md cap here.
