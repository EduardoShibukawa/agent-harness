---
name: hkit-verify
description: Use when running the fail-closed verification ladder before declaring a slice done.
---

# Verify — Fail-Closed Verification Ladder

> Every gate must pass; a missing/invalid gate is a failure, never a skip. Never use `--no-verify`.

## 1. Format and lint (Rust)
```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -q
```

## 2. Format and lint (Python)
```
cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q
```

## 3. Enforce file budgets
```
wc -l crates/*/src/*.rs data-ml/src/hkit_data/*.py data-ml/tests/*.py
```
- Rust ≤ 750 lines formatted; Python ≤ 750 lines formatted.

## 4. Harness verification + stop gate
```
hkit doctor --repo .
hkit intel --diff --jit --repo .
hkit verify --diff --ratchet --layer all
hkit hook stop
```

## 5. Fail-closed rules
- Invalid `harness.yaml`, format drift, `0 tests executed`, tampered receipt, ETL mismatch, or stale `blake3` tree → non-zero exit; do not proceed.
- Never write to Bronze (host session dirs, `opencode.db`, `alti/grouper`).

## 6. Post-implementation audit
- Map each brief AC to an executed test receipt (command, exit code, tests run > 0); an AC without one is unproven.
- When the diff touches risky logic, run `hkit verify --diff --tier3` and record the kill rate.

## 7. Report
Record each command + exit code in a `worker_result` JSON validated against `schemas/worker_result.schema.json`, and commit with a real SHA (never `--no-verify`).
