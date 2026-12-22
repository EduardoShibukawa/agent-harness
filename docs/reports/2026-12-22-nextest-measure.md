# cargo test vs cargo-nextest (workspace, 898 tests)

Warm run, same machine, base commit origin/main 0f6fc235.

- `cargo test -q --workspace`: 54.4 s wall, 898 passed, 0 failed.
- `cargo nextest run --workspace --no-fail-fast`: 30.3 s wall (Summary 29.8 s), 898 passed, 0 skipped.

Cold runs (includes compile): `cargo test` 75.5 s; nextest 24.9 s.

Not measured: flake rate, CI behavior, model tokens (test runs use none).
No CI change in this PR.

Repeat check: 3 runs each on the same base. `cargo test` 3/3 green, `cargo nextest` 3/3 green (exit 0, 898 tests). No flakes seen in 6 runs; this is a small sample, not a flake-rate estimate.
