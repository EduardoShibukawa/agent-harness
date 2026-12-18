# S4 sandbox receipt — 2026-12-18

SPEC-H62 T15 (AC-5). Adds a reproducible, content-bound receipt for the real-branch
sandbox denial suite. No change to the frozen `denial_test.exs` and no change to
`projects/orchestrator/lib/**`.

## What changed

- `.github/workflows/ci.yml`: new `sandbox-real` job.
  - `runs-on: macos-latest`, `needs: []`, `timeout-minutes: 20`. GitHub-hosted macOS is
    not under the hkit shim, so nested Seatbelt does not abort and the real branch applies.
  - Triggers: existing `pull_request` + `merge_group` (workflow-level).
  - Checks out the PR head (`github.event.pull_request.head.sha || github.sha`), sets up
    mise, runs `mix deps.get` + `mix compile --warnings-as-errors`.
  - Runs `mix test test/workshop/sandbox/denial_test.exs --trace --no-color`. `--trace`
    surfaces each test's captured `[SPEC-H62:AC-5] branch=…` line; no custom formatter or
    test edit is needed.
  - Gate: non-zero `mix test` exit, any `branch=fail_closed`, zero `branch=seatbelt`, or
    a parsed test count other than 9 fails the job before any receipt is written.
  - On success writes `.storage/receipts/sandbox_real.json` and uploads it with
    `actions/upload-artifact` pinned to `ea165f8d…` (v4.6.2); the artifact name and
    `git_sha` both carry the PR SHA.

## Branch counting

`Workshop.Sandbox.OsProfile.seatbelt_usable?/0` is a single global deny-default probe, so
the branch is uniform for the whole suite. The frozen suite prints the branch from six
`check/4` tests; the other three tests take the same branch without printing. Therefore
`seatbelt > 0` and `fail_closed = 0` means all 9 tests ran on the real branch, and the
receipt records `branch_counts: {seatbelt: 9, fail_closed: 0}` with `tests_run: 9`.
On a shimmed agent terminal the same suite prints 6 `branch=fail_closed` lines — the
negative path was exercised locally and the gate refused to emit a PASS receipt.

## Receipt shape

```json
{"git_sha":"<PR head SHA>","tree_hash":"<git tree SHA of HEAD>",
 "branch_counts":{"seatbelt":9,"fail_closed":0},"tests_run":9,"verdict":"PASS"}
```

`tree_hash` is bound with `git rev-parse HEAD^{tree}` at the checked-out PR SHA (clean
tree), so the receipt identifies the exact tree whose denial suite was run.

## Prior evidence verified

T11 re-run at `1723ca6a`: 9/9 `branch=seatbelt`, EXIT=0
(`docs/reports/2026-12-18-v1-plan-review.md` §2 item 1, §5; originally
`basslet/.storage/t11-v1-recheck.txt`). This task makes that proof reproducible in CI
instead of relying on a one-off terminal run.

## Verification performed

- `mise run workshop:check` → `Result: 264 passed` (exit 0).
- Gate negative: local `--trace` log has 6 `branch=fail_closed`, 0 `branch=seatbelt`,
  `Result: 9 passed` → gate exit 1, no receipt file.
- Gate positive: same log with `branch=seatbelt` → gate exit 0, receipt JSON with
  `seatbelt: 9`, `fail_closed: 0`, `tests_run: 9`, `verdict: PASS`.
- `.github/workflows/ci.yml` parses as YAML; the extracted `run` script passes
  `bash -n`; all actions pinned by commit SHA.

## AC mapping

AC-5 (capability API + sandbox) — the job proves the OS-sandbox branch of the denial
suite executes for real on an unshimmed macOS runner and binds the result to the PR SHA
and tree. Remaining proof: broker-driven re-run in H67 §5.4 (regression, not first proof).

## Non-goals

No required-check enforcement (owner-gated); no `@tag :skip` or test weakening; no
broker/channel work (SPEC-H67); no HANDOFF update.
