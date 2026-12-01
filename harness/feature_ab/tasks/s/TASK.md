# Add a Wilson score interval helper

## Goal
Add a module-level function to `harness/ab_test.py`:

```python
def wilson_interval(successes: int, n: int, z: float = 1.96) -> tuple[float, float]:
```

It returns the Wilson score interval `(lower, upper)` for a binomial proportion
with `successes` successes out of `n` trials and normal deviate `z`.

## Exact behavior rules
- Return `(lower, upper)`, each clamped to `[0.0, 1.0]` and rounded to 4 decimals.
- `n == 0` returns `(0.0, 1.0)`.
- `n < 0`, `successes < 0`, or `successes > n` raises `ValueError`.
- `z <= 0` raises `ValueError`.
- Example: `wilson_interval(3, 5) == (0.2307, 0.8824)`.

Module-level functions in this file start near `harness/ab_test.py:55`; place the
new function alongside them and keep the file importable as `harness.ab_test`.

## Tests
Add visible tests in a new `harness/tests/test_wilson.py` covering the normal
cases, the edge cases, and the rejected inputs. Follow the import style used in
`harness/tests/test_efficiency_eval.py`.

## Done when
The repo's scoped verify passes from the repo root:

```sh
uv run ruff format --check harness/
uv run ruff check harness/
uv run pytest -q harness/tests/
```

Keep every file at or below 750 lines, and do not add `# noqa` or `#[allow(`.
