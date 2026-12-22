---
kind: spec
id: AH-I003-S03
intent: AH-I003
milestone: B1
title: "Definition of Done checked on a real slice (H66 T08)"
state: draft
priority: 2
depends_on: [AH-I003-S01]
needs_mac: false
draft: S03-dod-gate-real-slice.draft.md
source: docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I003-S03 — Definition of Done checked on a real slice (H66 T08)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H66-acceptance-criteria-and-verification-recipes`](../../docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

`done` must mean recorded evidence, for our own slices too.

## Current state (evidence)

- `Workshop.Verify.DodGate` is pure and fail-closed, and its tests feed it a prepared evidence map.

## Scope

In:
- Build the evidence map from the latest hkit receipt, AC results and trace; expose it as `mix workshop.gate --dod`.
- Map the result to the milestone and the SPEC-H63 metric names.

Out:
- Any merge action.

## Done when

- [ ] **AC-1** The evidence map comes only from files; a missing file gives the matching reason atom.
- [ ] **AC-2** A receipt for another tree is `receipt_stale`.
- [ ] **AC-3** The output names milestone and metrics.
- [ ] **BC** Boundary check: the gate runs on a real `hkit verify` receipt, before and after a one-line change.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/verify/dod_evidence_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/verify/dod_evidence_test.exs test/workshop/verify/dod_gate_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/verify/dod_evidence_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I003-S03:AC-$n" -- \
  projects/orchestrator/test/workshop/verify/dod_evidence_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only dod_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the changed tree is refused as stale |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 260 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/verify/dod_evidence.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.gate.ex`
- `projects/orchestrator/test/workshop/verify/dod_evidence_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S03:AC-n`. |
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
