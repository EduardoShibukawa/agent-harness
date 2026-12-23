---
kind: spec
id: AH-I002-S06
intent: AH-I002
milestone: A3
title: "Cavaco never returns an empty answer as success"
state: running
priority: 2
depends_on: []
needs_mac: false
draft: S06-cavaco-nil-text.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:00Z
  spec_hash: ed7e82f296664efd838ce559efc414e8162d190405284b7b26c11b285b0feb8d
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge." (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready_with_caveats
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: ed7e82f296664efd838ce559efc414e8162d190405284b7b26c11b285b0feb8d
  at: 2026-12-22T22:10:07.376Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51182635862
pr: https://github.com/EduardoShibukawa/agent-harness/pull/115
updated: 2026-12-23
---

# AH-I002-S06 — Cavaco never returns an empty answer as success

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

`workshop.demo --real` cannot finish because the loop returns `{:ok, nil, ...}` (queue item A2c).

## Current state (evidence)

- `apps/cavaco/lib/cavaco/loop.ex` always returns `{:ok, ...}`. In both places where it calls the provider, `{:error, _reason}` becomes a nil text, so the reason is lost. Its `@spec` already promises `{:error, String.t()}`.
- A message with null or empty content passes as the final answer. A message without a `content` key becomes the invented text `Done (model returned no final text).`
- The provider keeps the reason: `Cavaco.Provider.chat_completion/2` returns `request failed (HTTP 401)` for a rejected key. No change is needed there.
- Checked on 2026-12-22 on `main` with an invalid key: the loop returns `{:ok, nil, ...}`, and `workshop.demo --real` says `model returned no text`.
- Which of the two happened with the free models is not confirmed; the fix must tell them apart.
- `workshop.demo` is the only caller in `lib/`. It already has a branch for `{:error, reason}`, which is never reached.

## Scope

In:
- `Cavaco.Loop.run/4` returns `{:error, reason}` with the provider's text for a provider error, in a normal step and in the last call after the step limit.
- It returns `{:error, {:empty_answer, %{reasoning: true | false}}}` when the final message has a missing, null, empty or blank `content`. `reasoning` is true when the message has a non-empty `reasoning_content` or `reasoning`. That text itself is never returned or logged.
- `workshop.demo` passes both on as `{:design_model_failed, reason}`; the branch for a nil text goes away.
- Existing tests that expect the old result change with it: two in `loop_test.exs` whose fake never gives a final text (`returns final answer when model cooperates`, `tool execution dispatches`), and `model returns no text` in `demo_test.exs`.

Out:
- Tool calling (AH-I004-S01), retries and `Workshop.Agent` (S03).

## Done when

- [ ] **AC-1** A provider error in the first step, and one in the last call after the step limit, come back as `{:error, reason}` with the provider's text.
- [ ] **AC-2** Missing, null, empty and blank content each give `:empty_answer`, with the right `reasoning` flag, and the reasoning text is not in the result. A normal answer still gives `{:ok, ...}`.
- [ ] **AC-3** `workshop.demo --real` returns the reason for both cases, and the judge command never starts.
- [ ] **BC-1** Boundary check: real calls with an invalid key report HTTP 401, from the loop and from the demo.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# ran <AC> <app dir> <mix test args>: exits 0, and a test named "AH-I002-S06:<AC> ..." ran and passed
ran() { ac=$1; app=$2; shift 2
  (cd "$app" && mix test --trace "$@") 2>&1 | tee "$TMPDIR/$ac.log"
  grep -Eq "AH-I002-S06:$ac .*\([0-9.]+ms\)" "$TMPDIR/$ac.log"; }

O=projects/orchestrator
C=apps/cavaco
ran AC-1 $C test/cavaco/loop_test.exs
ran AC-2 $C test/cavaco/loop_test.exs
ran AC-3 $O test/workshop/demo_test.exs
(cd $C && mix test)
# BC-1: real provider, invalid key, first the loop and then the demo
(cd $C && OPENAI_API_KEY=invalid mix run -e '
  {:error, reason} = Cavaco.Loop.run([%{"role" => "user", "content" => "hi"}], [], %{},
    model: "openrouter/openai/gpt-4o-mini")
  true = reason =~ "HTTP 401"')
mkdir "$TMPDIR/fixture"
rc=0; (cd $O && OPENAI_API_KEY=invalid mix workshop.demo --real --model openrouter/openai/gpt-4o-mini --fixture "$TMPDIR/fixture") \
  > "$TMPDIR/demo.log" 2>&1 || rc=$?
test "$rc" -ne 0
grep -q 'design_model_failed.*HTTP 401' "$TMPDIR/demo.log"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC-1` line | cloud | the loop and the demo both name HTTP 401; no real key is needed |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 2.

- No other SPEC comes first. S07 starts after this one; both edit `workshop.demo.ex`.

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 230 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `apps/cavaco/lib/cavaco/loop.ex`
- `apps/cavaco/test/cavaco/loop_test.exs`
- `projects/orchestrator/lib/mix/tasks/workshop.demo.ex`
- `projects/orchestrator/test/workshop/demo_test.exs`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each AC has a test named `AH-I002-S06:AC-n ...`, and the verifier proves that it ran and passed. A name in a comment, a skipped test or zero matches does not count. |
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

- `Cavaco.Loop.run/4` changes its error contract; its only production caller changes in the same slice.
- S07 also edits `workshop.demo.ex` and starts after this SPEC.
- Revert to roll back.

## Questions for the owner

None. No open question. The SPEC still needs the owner's approval.
