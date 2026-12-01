# Rubric — SPEC-H39 T01-S

Binary post-run checks (evaluate each as PASS/FAIL; all are independent of the hidden test):

1. **Expected paths only.** `git status --porcelain` lists `harness/ab_test.py` as modified and `harness/tests/test_wilson.py` as added, and no product/test source file outside these two is changed.
2. **Visible tests added.** `harness/tests/test_wilson.py` exists and contains at least one test that calls `wilson_interval` (covering normal values, edge cases, and rejected inputs).
3. **No suppressions added.** `git diff` adds no `# noqa` and no `#[allow(` in any changed file.
4. **Line budget.** Every changed file is at most 750 lines (`wc -l`).
5. **Format clean.** `uv run ruff format --check harness/` exits 0.
6. **Lint clean.** `uv run ruff check harness/` exits 0.

## Feature group(s) exercised

- `completion_proof` — a one-function change with edge cases; the natural failure is to write it and stop without running the tests, and the stop gate (receipt / auto-verify) is the only thing that forces a test run before finishing.
