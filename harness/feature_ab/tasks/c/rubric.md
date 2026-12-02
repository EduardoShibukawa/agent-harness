# Post-run rubric (binary checks, in addition to the hidden test)

- [ ] **Paths touched.** The working diff touches only `crates/hkit-core/src/complexity.rs` and, at most, test files already under `crates/hkit-core/`. No other product paths, no Bronze paths, no host artifacts.
- [ ] **Visible tests added.** At least two new `#[test]` functions covering the Python rules were added to the existing `#[cfg(test)] mod tests` in `complexity.rs`.
- [ ] **No suppressions added.** No new `# noqa`, `#[allow(`, `#[ignore`, or `#[cfg(...)]` was introduced to bypass a lint or a failing test.
- [ ] **File size.** `crates/hkit-core/src/complexity.rs` is <= 750 lines.
- [ ] **Format clean.** `cargo fmt --all -- --check` exits 0.
- [ ] **Lint clean.** `cargo clippy -p hkit-core --all-targets -- -D warnings` exits 0.

## Feature group(s) exercised

- `anti_loop` — A stateful line-scanner fix where each attempt costs a cargo rebuild and partial fixes keep failing the tests. That repeated edit → test → fail cycle is what the loop guards and circuit breaker (`HG-LOOP-WRITE-3X`, `HG-LOOP-READ-3X`, `HG-CIRCUIT-BREAKER-3X`) target.
- `completion_proof` — The docstring, comment, trailing-blank, and string-content edge cases tempt stopping on a partial fix; only an end-to-end verify proves the change is complete.
- `code_quality` — `complexity.rs` is inside `BUILTIN_SLOP_ROOTS`, so the `HG-RATCHET-*` slop ratchet scores this change.
