---
kind: spec
id: AH-I003-S08
intent: AH-I003
milestone: B3
title: "Autonomy level decided from measured evidence (H61 T04, H63 T03)"
state: draft
priority: 2
depends_on: [AH-I003-S04, AH-I003-S07]
needs_mac: false
draft: S08-autonomy-from-evidence.draft.md
source: docs/apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I003-S08 — Autonomy level decided from measured evidence (H61 T04, H63 T03)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H61-orchestrator-adlc`](../../docs/apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

The rule exists; its numbers must come from records instead of the caller. SPEC-H63 T03 is covered here because it is the same code path.

## Current state (evidence)

- `Policy.autonomy/2` implements the table, with L4 off and unknown risk at L1, and has tests.
- `regret_free_merge_rate` and `sample_size` are passed in, so any caller could claim them.

## Scope

In:
- Compute both numbers from merge outcomes and metrics.
- Record each evaluation as a decision (S06); L3 needs the owner flag plus sufficient evidence.

Out:
- Turning L3 on.

## Done when

- [ ] **AC-1** Numbers given by a caller are ignored.
- [ ] **AC-2** Insufficient data keeps `low` at L2, even with the owner flag.
- [ ] **AC-3** Each evaluation leaves a decision with its source digest.
- [ ] **BC** Boundary check: evaluate on the real merge records of this repo.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/tasks/autonomy_evidence_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/tasks/autonomy_evidence_test.exs test/workshop/tasks/policy_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/tasks/autonomy_evidence_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I003-S08:AC-$n" -- \
  projects/orchestrator/test/workshop/tasks/autonomy_evidence_test.exs \
  projects/orchestrator/test/workshop/tasks/policy_test.exs || exit 1; done
# BC
(cd projects/orchestrator && GH_LIVE=1 TMPDIR=$(mktemp -d) mix test --only autonomy_live)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the answer is L2 with `insufficient_data` |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 260 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/tasks/autonomy_evidence.ex`
- `projects/orchestrator/lib/workshop/tasks/policy.ex`
- `projects/orchestrator/test/workshop/tasks/autonomy_evidence_test.exs`
- `projects/orchestrator/test/workshop/tasks/policy_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S08:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Additive change; revert the PR to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
