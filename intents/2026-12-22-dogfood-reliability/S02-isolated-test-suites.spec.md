---
kind: spec
id: AH-I002-S02
intent: AH-I002
milestone: A1
title: "Test suites run in parallel without sharing state"
state: draft
priority: 1
depends_on: []
needs_mac: false
draft: S02-isolated-test-suites.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I002-S02 — Test suites run in parallel without sharing state

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

Two suites running together must not break each other, otherwise no later verifier is trustworthy (queue item A7).

## Current state (evidence)

- Many ExUnit files name temporary databases with `:rand.uniform()`. ExUnit seeds `:rand`, so rerunning a seed reuses old files: seed 1 gave 19 failures with a shared temp dir and none with a fresh one.
- `test/workshop/intent/workflow_test.exs:10` hardcodes a `/tmp` path; tests also read the developer's keychain, so CI behaves differently.
- Rust tests under `crates/` call `set_var` in about 100 places; under load this caused flaky failures and poisoned locks.

## Scope

In:
- A private, short temp dir and no keychain or provider key for each ExUnit run, set in `test_helper.exs`.
- Unique temp names where a fixed path is used today.
- `hkit-cli` tests that change the environment share one poison-tolerant guard.

Out:
- `agent_test.exs` (S03 owns it).
- Rewriting production code to avoid environment variables.

## Done when

- [ ] **AC-1** Each ExUnit run uses its own temp dir and sees no real key.
- [ ] **AC-2** The orchestrator suite passes twice with the same seed.
- [ ] **AC-3** A panic in one environment test does not fail the others.
- [ ] **BC** Boundary check: two full orchestrator suites run at the same time.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/isolation_test.exs) && (cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/isolation_test.exs)
# AC-2
(cd projects/orchestrator && mix test --seed 1 && mix test --seed 1)
# AC-3
cargo test -p hkit-cli env_guard_survives_panic 2>&1 | grep -E '^test .*env_guard_survives_panic.* ok$'
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I002-S02:AC-$n" -- \
  projects/orchestrator/test/test_helper.exs \
  projects/orchestrator/test/workshop/isolation_test.exs \
  projects/orchestrator/test/workshop/intent/workflow_test.exs \
  projects/orchestrator/test/workshop/harness/hkit_test.exs \
  apps/cavaco/test/test_helper.exs \
  apps/cavaco/test/cavaco/isolation_test.exs \
  crates/hkit-cli/src/test_env.rs \
  crates/hkit-cli/src/end_gate_tests.rs \
  crates/hkit-cli/src/stop_quality_tests.rs || exit 1; done
# BC
(cd projects/orchestrator && MIX_ENV=test mix compile && (mix test --no-compile --seed 1 & a=$!; mix test --no-compile --seed 1 & b=$!; wait $a && wait $b))
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | both runs exit 0 |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high (`crates/hkit-cli/`)**.
- 2 slice(s), the largest about 220 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/test/test_helper.exs`
- `projects/orchestrator/test/workshop/isolation_test.exs`
- `projects/orchestrator/test/workshop/intent/workflow_test.exs`
- `projects/orchestrator/test/workshop/harness/hkit_test.exs`
- `apps/cavaco/test/test_helper.exs`
- `apps/cavaco/test/cavaco/isolation_test.exs`
- `crates/hkit-cli/src/test_env.rs`
- `crates/hkit-cli/src/main.rs`
- `crates/hkit-cli/src/end_gate_tests.rs`
- `crates/hkit-cli/src/stop_quality_tests.rs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I002-S02:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Unix socket paths have a length limit, so the temp dir stays short.
- Test-only change; revert to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
