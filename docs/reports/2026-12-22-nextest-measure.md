---
type: Report
id: NEXTEST-MEASURE-2026-12-22
title: "cargo test vs cargo-nextest on the workspace (2026-12-22)"
description: "Wall time of the Rust workspace tests with cargo test and with cargo-nextest (one process per test), warm and cold, and a 3-run repeat check. Input for the owner's decision on running the suite with nextest."
rag_index: false
tags: [tests, ci, flakes]
related:
  - docs/audit/2026-12-22.md
created: 2026-12-22T00:00:00Z
---

# cargo test vs cargo-nextest (workspace, 898 tests)

Warm run, same machine, base commit origin/main 0f6fc235.

- `cargo test -q --workspace`: 54.4 s wall, 898 passed, 0 failed.
- `cargo nextest run --workspace --no-fail-fast`: 30.3 s wall (Summary 29.8 s), 898 passed, 0 skipped.

Cold runs (includes compile): `cargo test` 75.5 s; nextest 24.9 s.

Why it matters: nextest runs each test in its own process, so a test that changes `PATH` or another env var cannot affect a test running beside it. That is the root of the flakes fixed in #64, #65, #93 and #99.

Not measured: flake rate, CI behavior, model tokens (test runs use none).
No CI change in this PR.

Repeat check: 3 runs each on the same base. `cargo test` 3/3 green, `cargo nextest` 3/3 green (exit 0, 898 tests). No flakes seen in 6 runs; this is a small sample, not a flake-rate estimate.
