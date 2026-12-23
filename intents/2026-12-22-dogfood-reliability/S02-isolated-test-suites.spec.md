---
kind: spec
id: AH-I002-S02
intent: AH-I002
milestone: A1
title: "Test suites run in parallel without sharing state"
state: approved
priority: 1
depends_on: []
needs_mac: false
draft: S02-isolated-test-suites.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:00Z
  spec_hash: 0be66610e2d1fd0fc5caf641a1a12aef231f9681c41d15967b1eafdc730cbb10
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge." (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 0be66610e2d1fd0fc5caf641a1a12aef231f9681c41d15967b1eafdc730cbb10
  at: 2026-12-22T22:01:25.398Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51180686301
pr: null
updated: 2026-12-23
---

# AH-I002-S02 — Test suites run in parallel without sharing state

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

Two suites running together must not break each other, otherwise no later verifier is trustworthy (queue item A7).

## Current state (evidence)

- 45 lines in the ExUnit suites use `:rand.uniform` for temporary names. ExUnit seeds `:rand`, so rerunning a seed reuses old files: seed 1 gave 19 failures with a shared temp dir and none with a fresh one.
- `projects/orchestrator/test/workshop/intent/workflow_test.exs:10` hardcodes a `/tmp` path.
- `apps/cavaco/lib/cavaco/secrets.ex` falls back from the environment to the keychain and to two auth files in the home folder, so tests see real keys on a developer machine and none in CI.
- `crates/hkit-cli/src/main_tests.rs:10` already has a shared `ENV_LOCK` for tests that change the environment. Every call recovers from a poisoned lock except one: `crates/hkit-cli/src/mutation_tests.rs:249` still uses `.lock().unwrap()`, so one panic makes it fail too (the calls in `stop_quality_tests.rs` were fixed in PR #93). The gap is this call, not a missing lock.

## Scope

In:
- In both `test_helper.exs` files: a new temp dir for each run, created under the inherited `TMPDIR`, short and removed at the end.
- In the same files: no real key. Provider key variables are removed, `CAVACO_KEYCHAIN_CMD` points to a command that finds nothing, and `CAVACO_PI_AUTH_PATH` and `CAVACO_OPENCODE_AUTH_PATH` point to missing files.
- The `:openai_live` test keeps working: the helper saves `OPENAI_API_KEY` in the application environment before removing it, and `agent_live_test.exs` changes from `System.get_env` to that saved value. No other test reads it.
- A unique temp name in `workflow_test.exs`.
- One `env_guard()` helper next to `ENV_LOCK` that recovers from a poisoned lock; the call in `mutation_tests.rs` uses it.

Out:
- `agent_test.exs` (S03 owns it).
- Rewriting all 45 names: the private dir per run already separates them.
- Production code, including `set_var` in `run.rs`.

## Done when

- [ ] **AC-1** In both apps, two runs that inherit the same `TMPDIR` use different temp dirs, and a key planted in the environment, the keychain command or the auth files is not resolved. There is one test per case: `temp-dir` (starts two child runs and compares their dirs), `env`, `keychain`, `auth-files`.
- [ ] **AC-2** The orchestrator and Cavaco suites each pass twice with the same seed and the same inherited `TMPDIR`.
- [ ] **AC-3** A panic while holding the environment lock does not fail the next test that takes it, and no test takes the lock with `.unwrap()`.
- [ ] **BC-1** Boundary check: two full orchestrator suites run at the same time with the same seed and the same inherited `TMPDIR`.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# ran <AC> <app dir> <mix test args>: exits 0, and a test named "AH-I002-S02:<AC> ..." ran and passed
ran() { ac=$1; app=$2; shift 2
  (cd "$app" && mix test --trace "$@") 2>&1 | tee "$TMPDIR/$ac.log"
  grep -Eq "AH-I002-S02:$ac .*\([0-9.]+ms\)" "$TMPDIR/$ac.log"; }
# suite_ok <log>: the ExUnit summary shows executed tests and no failure
suite_ok() { grep -E '^(Result: )?[1-9][0-9]* (passed|tests?)' "$1" | grep -vq '[1-9][0-9]* fail'; }
# ran_rs <crate> <test name>: cargo exits 0, and exactly one test with this name ran and passed
ran_rs() { cargo test -p "$1" "$2" 2>&1 | tee "$TMPDIR/$2.log"
  test "$(grep -Ec "^test ([a-z_0-9]+::)*$2 \.\.\. ok$" "$TMPDIR/$2.log")" -eq 1; }

# AC-1
export OPENAI_API_KEY=planted
for s in temp-dir env keychain auth-files; do
  ran "AC-1 $s" projects/orchestrator test/workshop/isolation_test.exs
  ran "AC-1 $s" apps/cavaco test/cavaco/isolation_test.exs
done
unset OPENAI_API_KEY
# AC-2: the shared TMPDIR is on purpose; it is what fails today
for app in projects/orchestrator apps/cavaco; do for i in 1 2; do
  (cd "$app" && mix test --seed 1) 2>&1 | tee "$TMPDIR/suite.log"
  suite_ok "$TMPDIR/suite.log"
done; done
# AC-3
ran_rs hkit-cli env_guard_survives_panic
if grep -rnE 'ENV_LOCK\.lock\(\)\.unwrap\(\)' crates/hkit-cli/src; then exit 1; fi
# BC-1
(cd projects/orchestrator && MIX_ENV=test mix compile)
(cd projects/orchestrator && exec mix test --no-compile --seed 1) > "$TMPDIR/a.log" 2>&1 & a=$!
(cd projects/orchestrator && exec mix test --no-compile --seed 1) > "$TMPDIR/b.log" 2>&1 & b=$!
ra=0; wait "$a" || ra=$?; rb=0; wait "$b" || rb=$?
test "$ra" -eq 0; test "$rb" -eq 0
for l in a b; do suite_ok "$TMPDIR/$l.log"; done
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC-1` line | cloud | both runs exit 0 and executed tests |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 1.

- No other SPEC comes first. S03 and S10 start after this one.
- PR #80 (merged on 2026-12-22) edited `agent_live_test.exs`; task 1 starts from a `main` that has it.

## Size and risk

- Risk class: **high (`crates/hkit-cli/`)**.
- 2 slice(s), the largest about 200 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/test/test_helper.exs`
- `projects/orchestrator/test/workshop/isolation_test.exs`
- `projects/orchestrator/test/workshop/intent/workflow_test.exs`
- `projects/orchestrator/test/workshop/agent_live_test.exs`
- `apps/cavaco/test/test_helper.exs`
- `apps/cavaco/test/cavaco/isolation_test.exs`
- `crates/hkit-cli/src/main_tests.rs`
- `crates/hkit-cli/src/mutation_tests.rs`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each ExUnit AC has a test named `AH-I002-S02:AC-n ...`, AC-3 has a named Rust test, and the verifier proves that they ran and passed. A name in a comment, a skipped test or zero matches does not count. |
| L2 parallel runs | The verifier exports one private, short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC-1` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |
| L11 exit codes | `pipefail` is on; no gate is piped into `tail`. |
| L15 judge runs | The judge runs with the hkit stop gate off, in a checkout where it cannot overwrite verdicts or baselines. |

## Risks and rollback

- Unix socket paths have a length limit, so the temp dir stays short.
- Removing the key too early breaks the live OpenAI workflow. After the merge, check its next run on `main` (L6).
- Test-only change; revert to roll back.

## Questions for the owner

None. No open question. The SPEC still needs the owner's approval.
