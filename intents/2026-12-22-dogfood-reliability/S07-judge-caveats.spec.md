---
kind: spec
id: AH-I002-S07
intent: AH-I002
milestone: A3
title: "Close the open caveats of the fail-closed judge"
state: draft
priority: 3
depends_on: [AH-I002-S06]
needs_mac: false
draft: S07-judge-caveats.draft.md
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

# AH-I002-S07 — Close the open caveats of the fail-closed judge

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

The review of PR #65 accepted the judge with caveats, and one low finding stayed open (queue items A2b/D6h and A2e).

## Current state (evidence)

- `workshop.demo.ex` hardcodes `validator_model: google/judge`, which defeats the different-family check.
- `depends: false` in a design packet becomes an empty list instead of being rejected.
- The `hkit-judge` example in the `Pipeline.Judge` docs exits 2.
- SPEC-H74 and `docs/INDEX.md` still say `Pipeline.Judge` always passes.

## Scope

In:
- Record the model that really judged; reject a judge of the same family as the author.
- Reject a non-list `depends`; remove the process-dictionary shortcut in the demo.
- Keep judge stderr, redacted and bounded, in the escalation reason; fix the example and the stale status text.

Out:
- Long diffs (S08).

## Done when

- [ ] **AC-1** The verdict carries the real judge model, and a same-family judge escalates.
- [ ] **AC-2** `depends: false` is rejected as an invalid packet.
- [ ] **AC-3** Judge stderr reaches the reason, redacted.
- [ ] **AC-4** No doc says the judge always passes.
- [ ] **BC** Boundary check: the documented judge command runs and gives a parsable verdict.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/pipeline/judge_test.exs test/workshop/demo_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/demo_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/pipeline/judge_test.exs)
# AC-4
! grep -rnE 'Judge.? always passes' docs/INDEX.md docs/apps && bun scripts/spec_status.ts
# Every AC is cited by a test (L1)
for n in 1 2 3 4; do git grep --untracked -q "AH-I002-S07:AC-$n" -- \
  projects/orchestrator/test/workshop/pipeline/judge_test.exs \
  projects/orchestrator/test/workshop/demo_test.exs || exit 1; done
# BC
(cd projects/orchestrator && mix test --only judge_command)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the real `hkit-judge` process is started; verdict is pass, fail or escalate, never a crash |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **critical (edits a file under `docs/apps/*/specs/`)**.
- 1 slice(s), the largest about 260 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/pipeline/judge.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.demo.ex`
- `projects/orchestrator/test/workshop/pipeline/judge_test.exs`
- `projects/orchestrator/test/workshop/demo_test.exs`
- `docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md`
- `docs/INDEX.md`
- `docs/status/ESTADO-ATUAL.md`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I002-S07:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- A stricter family check can escalate more often; that is the safe direction.
- Revert to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
