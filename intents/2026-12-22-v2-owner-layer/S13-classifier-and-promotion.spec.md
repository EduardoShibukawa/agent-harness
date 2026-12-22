---
kind: spec
id: AH-I004-S13
intent: AH-I004
milestone: C5
title: "Local classifier, promoted only on evidence (H77 T02, T05)"
state: draft
priority: 4
depends_on: [AH-I004-S12, AH-I004-S08]
needs_mac: true
draft: S13-classifier-and-promotion.draft.md
source: docs/apps/workshop/specs/SPEC-H77-decision-ladder-and-local-classifiers.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I004-S13 — Local classifier, promoted only on evidence (H77 T02, T05)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H77-decision-ladder-and-local-classifiers`](../../docs/apps/workshop/specs/SPEC-H77-decision-ladder-and-local-classifiers.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Repeated decisions should become cheap, but only when measured.

## Current state (evidence)

- `Decision.Classifier` matches words such as `yes` and `no`.
- `Decision.Promotion` compares one score and needs no owner approval; `Decision.Dataset` does not redact.

## Scope

In:
- A redacted, versioned dataset from audit events; a small local model file with its data digest.
- Promotion needs a fixed sample, no regression and a recorded owner approval; rollback is one action.

Out:
- LoRA or LLM fine-tuning; network services.

## Done when

- [ ] **AC-1** The same data and seed give the same artifact digest; a corrupt or missing artifact falls through.
- [ ] **AC-2** A planted secret never reaches the dataset.
- [ ] **AC-3** Without sample or approval nothing is promoted; rollback restores the old version.
- [ ] **BC** Boundary check: train and evaluate on the real audit events of S12.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/decision/classifier_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/decision/dataset_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/decision/promotion_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S13:AC-$n" -- \
  projects/orchestrator/test/workshop/decision/dataset_test.exs \
  projects/orchestrator/test/workshop/decision/classifier_test.exs \
  projects/orchestrator/test/workshop/decision/promotion_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only classifier_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | mac | held-out accuracy is reported against the rule layer; below the sample the answer is `insufficient_data` |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/decision/dataset.ex`
- `projects/orchestrator/lib/workshop/decision/classifier.ex`
- `projects/orchestrator/test/workshop/decision/dataset_test.exs`
- `projects/orchestrator/test/workshop/decision/classifier_test.exs`
- `projects/orchestrator/lib/workshop/decision/promotion.ex`
- `projects/orchestrator/test/workshop/decision/promotion_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S13:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Revert the PR to roll back.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | Blocking: the Mac runner only has the jobs `verify`, `doctor` and `dogfood`. How does this live check run? | (a) add a `live-tests` job to `scripts/mac_runner_job.ts`; (b) you run it by hand on the Mac | (a), once, for all SPECs that need it | | |
