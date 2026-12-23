---
kind: spec
id: AH-I002-S03
intent: AH-I002
milestone: A2
title: "The goal loop reports the real provider error"
state: approved
priority: 1
depends_on: [AH-I002-S02, AH-I001-S01]
needs_mac: false
draft: S03-goal-loop-provider-errors.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:00Z
  spec_hash: 0e0ece40b2fca67e9d4c3bd73ef08c73a9b272c88ab3e8740ba610d8bdf1cecc
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge." (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 0e0ece40b2fca67e9d4c3bd73ef08c73a9b272c88ab3e8740ba610d8bdf1cecc
  at: 2026-12-22T22:06:04.325Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51181866609
pr: null
updated: 2026-12-23
---

# AH-I002-S03 — The goal loop reports the real provider error

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

An auth, quota or network failure must not look like a silent model. This unblocks fallback (S05) and honest run records (S04). Queue item A1/D9.

## Current state (evidence)

- `curl_args` in `projects/orchestrator/lib/workshop/agent.ex` never asks curl for the HTTP status, so a rejected key ends as `no final answer`.
- The agent loop drops the reason: it turns `{:error, _reason}` from the model call into a missing answer, and `turn_with_usage/2` then returns `"no final answer"`.
- `goal.json` keeps only `turn` and `reason` for each error, writes the raw reason a second time in `verify_tail`, and the loop spends a second turn on an error that cannot recover.
- The unmerged branch `dogfood/d9-goal-errors` (queue item D9e) classifies errors but reads the status from the first line, which real curl never prints: a bogus key becomes `transport`, not `auth`. See "Existing implementation" below.
- The fake curls in its tests print an invented format, so the tests passed while the real call failed.
- PR #72 (AH-I001-S01, merged) changed `agent.ex` and `workshop.goal.ex`: token usage, fast failure without a local model, full model name for credentials. AH-I001-S01 is `done` on `main`; its pilot (PR #79) also edited `agent.ex`.

## Existing implementation (reference only)

Branch `dogfood/d9-goal-errors`, head `dea5b801`, one commit marked "unverified, do not merge" by the Orca orchestrator (386 added, 39 removed lines in 6 files), 72 commits behind `main` at `229b1bd`. Checked by Claude on 2026-12-22 by reading the diff:

1. **Status never read.** `curl_args` has no `-w`; `split_http_code/1` parses the first line of the body, so every real HTTP error falls to `transport`. This is the "bogus key recorded as transport" left open in its commit message.
2. **A test that leaks state.** "URL built from provider base when only key is in env" (`agent_test.exs`, not async) sets `OPENAI_API_KEY`, deletes `OPENAI_API_BASE`, and on exit deletes the key instead of restoring the previous values. Later tests in the same run, and a developer's own key, lose their environment. Its fake curl prints the status first, the invented format above.
3. **Undoes PR #72.** It calls `resolve_credentials(model, opts)` again, where `main` resolves with the full model name from the request body.
4. **Other names.** Its kinds (`rate_limited`, `not_found`, `step_limit`, `unknown`) differ from the table below, and `auth` only stops on the second auth error in a row.

Claude's default, recorded under the owner's instruction to follow the recommendation on everything that is not a real blocker or an architecture call (chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, 2026-12-22): the executor writes this SPEC fresh on `main` and does not rebase D9e. Items 1 and 3 sit at the core of the change, and `agent.ex` has moved under it (#72, #79, #80 and #87, all merged). It may copy D9e's ideas that the table keeps: the structured error map, the loop passing the reason on, and one clear line per error. Once this SPEC is `done`, the branch can be deleted.

## Scope

In:
- Ask curl for the status with `-w '\n%{http_code}'` and read it from the last line. Output without a status line (the existing fakes) still works, with status `null`.
- The loop passes the error on, and `Workshop.Agent.turn_with_usage/2` returns `{:error, %{kind, status, message}}`. `chat/2` and `turn/2` keep returning `{:error, message}` with the redacted text, so no other caller or test changes.
- Classify by this table, first match wins:

  | Input | `kind` | `status` |
  |---|---|---|
  | curl exits non-zero (refused, DNS, timeout) | `transport` | `null` |
  | no key found, no request made | `auth` | `null` |
  | HTTP 401 or 403 | `auth` | that code |
  | HTTP 429 | `rate_limit` | 429 |
  | any other HTTP status of 400 or more | `http` | that code |
  | HTTP 200 or no status line, and an integer `error.code` in the body | 401 or 403: `auth`; 429: `rate_limit`; other: `http` | the `error.code` |
  | any other `error` body, or a body that is not a valid answer | `http` | the HTTP status or `null` |
  | valid answer without final text, or step limit reached | `no_answer` | `null` |

  A valid answer has `choices[0].message`. An HTTP status of 400 or more always wins over `error.code`.

- Each entry of `metrics.errors` in `goal.json` has `kind`, `status`, `turn` (the attempted turn, starting at 1) and `reason` (redacted). `verify_tail` gets the same redacted text.
- `auth` stops the goal on that turn with status `error` and a non-zero exit. The other kinds keep today's limit of two errors in a row.
- A test that sets a provider variable (`*_API_KEY`, `*_API_BASE`, `WORKSHOP_CURL`) restores its previous value on exit, or unsets it only when it was unset before. No test deletes a variable it found set.

Out:
- Provider fallback (S05).
- Token usage and the local-model health check (AH-I001-S01).

## Done when

- [ ] **AC-1** Each row of the table gives its `kind` and `status`. The refused connection uses the real curl on a closed loopback port; the fakes print the body first and the status last.
- [ ] **AC-2** `goal.json` keeps kind, status, turn and reason for each error, and a planted key that the provider echoes is nowhere in the file, `verify_tail` included.
- [ ] **AC-3** An auth error stops the goal after one turn; a `rate_limit` error does not. The existing goal scenarios still pass, unchanged.
- [ ] **AC-4** With `OPENAI_API_KEY` and `OPENAI_API_BASE` set to sentinel values before the run, both still hold the same values after the new and changed tests have run, in the same VM.
- [ ] **BC-1** Boundary check: a real request to the provider with an invalid key, with three turns allowed, stops after one.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# ran <AC> <app dir> <mix test args>: exits 0, and a test named "AH-I002-S03:<AC> ..." ran and passed
ran() { ac=$1; app=$2; shift 2
  (cd "$app" && mix test --trace "$@") 2>&1 | tee "$TMPDIR/$ac.log"
  grep -Eq "AH-I002-S03:$ac .*\([0-9.]+ms\)" "$TMPDIR/$ac.log"; }

O=projects/orchestrator
# AC-1
ran AC-1 $O test/workshop/agent_errors_test.exs
# AC-2
ran AC-2 $O test/workshop/goal_errors_test.exs
# AC-3
ran AC-3 $O test/workshop/goal_errors_test.exs
git diff --exit-code "$(git merge-base HEAD origin/main)" -- $O/test/workshop/goal_scenarios_test.exs
(cd $O && mix test --trace --only scenario) 2>&1 | tee "$TMPDIR/scenario.log"
for s in a b c d; do grep -Eq "test $s\) .*\([0-9.]+ms\)" "$TMPDIR/scenario.log"; done
# AC-4: env_restored_test.exs registers an ExUnit.after_suite hook that writes both
# variables to $AH_ENV_AFTER once every test of this VM has run
(cd $O && AH_ENV_AFTER="$TMPDIR/env-after" OPENAI_API_KEY=sentinel-not-a-key \
  OPENAI_API_BASE=http://127.0.0.1:9/v1 mix test --trace \
  test/workshop/agent_errors_test.exs test/workshop/goal_errors_test.exs test/workshop/agent_test.exs \
  test/workshop/env_restored_test.exs) 2>&1 | tee "$TMPDIR/AC-4.log"
grep -Eq "AH-I002-S03:AC-4 .*\([0-9.]+ms\)" "$TMPDIR/AC-4.log"
test "$(cat "$TMPDIR/env-after")" = "sentinel-not-a-key http://127.0.0.1:9/v1"
# Existing callers keep the string message
(cd $O && mix test test/workshop/agent_test.exs test/workshop/agent_secrets_test.exs test/workshop/agent_usage_test.exs)
# BC-1: real curl, real provider, invalid key
D="$TMPDIR/goal"; mkdir "$D"
rc=0; (cd $O && env -u WORKSHOP_CURL -u OPENAI_API_BASE OPENAI_API_KEY=invalid \
  mix workshop.goal --workdir "$D" --model openai/gpt-4o-mini --max-turns 3 --goal hi) || rc=$?
test "$rc" -ne 0
jq -e '.status == "error" and .turn == 1 and (.metrics.errors | length) == 1
  and .metrics.errors[0].kind == "auth" and .metrics.errors[0].status == 401' "$D/.storage/goal.json"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC-1` line | cloud | `goal.json` says `auth`, 401, one turn; no real key is needed |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: AH-I002-S02, AH-I001-S01; needs_mac: false; priority: 1.

- S02 lands first, so the new tests are isolated.
- AH-I001-S01 must be `done` first: its pilot (PR #79, merged on 2026-12-22) edited `agent.ex`. The owner chose to wait for it (INTENT Q1).
- S04 and S05 start after this SPEC.

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 230 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/agent.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`
- `projects/orchestrator/test/workshop/agent_errors_test.exs`
- `projects/orchestrator/test/workshop/goal_errors_test.exs`
- `projects/orchestrator/test/workshop/env_restored_test.exs`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each AC has a test named `AH-I002-S03:AC-n ...`, and the verifier proves that it ran and passed. A name in a comment, a skipped test or zero matches does not count. |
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

- Error text can echo a key: redact before writing (AC-2).
- S02 lands first: these tests write temp files and must not see a real key or share a temp dir.
- AH-I001-S01 must be `done` first: its pilot edits the same two files. S04 and S05 start after this SPEC.
- PR #87 (merged on 2026-12-22, not a SPEC) changed `call_model/3` in `agent.ex` to quote an unparsed provider body: its `response_snippet/2` is the `message` of the `http` row.
- Revert restores today's generic message. No state file is migrated.

## Questions for the owner

None. No open question. The SPEC still needs the owner's approval.
