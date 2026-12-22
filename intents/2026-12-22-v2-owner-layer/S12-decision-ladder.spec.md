---
kind: spec
id: AH-I004-S12
intent: AH-I004
milestone: C5
title: "Decision ladder: rules, judge, then LLM (H77 T01, T03, T04)"
state: draft
priority: 3
depends_on: [AH-I004-S07]
needs_mac: true
draft: S12-decision-ladder.draft.md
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

# AH-I004-S12 — Decision ladder: rules, judge, then LLM (H77 T01, T03, T04)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H77-decision-ladder-and-local-classifiers`](../../docs/apps/workshop/specs/SPEC-H77-decision-ladder-and-local-classifiers.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

The cheapest layer that is sure enough should decide.

## Current state (evidence)

- `Decision.Model.judge/1` sets confidence from the length of the text.
- `Decision.Ladder` has no caller; `LlmLast.run/2` calls no model; `Audit.record/1` returns its input.
- `Decision.Escalation` treats missing confidence as 1.0.

## Scope

In:
- The judge layer calls the existing `Pipeline.Judge`; the fake is deleted.
- One audit event per decision with layer, reason, confidence, cost and trace id.
- First use: model tier and owner-in-the-loop in the pipeline.

Out:
- The trained classifier (S13): its layer falls through until then.

## Done when

- [ ] **AC-1** Order is fixed; error or low or missing confidence goes to the next layer; the end is an error.
- [ ] **AC-2** A failed deterministic gate cannot be overruled by a later layer.
- [ ] **AC-3** The LLM layer refuses a request without ACs and verifier, and records cost.
- [ ] **BC** Boundary check: twenty real decisions from recorded runs go through the ladder with the real judge.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/decision/ladder_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/decision/ladder_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/decision/llm_last_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S12:AC-$n" -- \
  projects/orchestrator/test/workshop/decision/ladder_test.exs \
  projects/orchestrator/test/workshop/decision/llm_last_test.exs || exit 1; done
# BC
(cd projects/orchestrator && JUDGE_LIVE=1 TMPDIR=$(mktemp -d) mix test --only ladder_live)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | mac | every decision has an audit event; the share per layer is in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/decision/ladder.ex`
- `projects/orchestrator/lib/workshop/decision/policy.ex`
- `projects/orchestrator/lib/workshop/decision/model.ex`
- `projects/orchestrator/lib/workshop/decision/escalation.ex`
- `projects/orchestrator/lib/workshop/decision/audit.ex`
- `projects/orchestrator/test/workshop/decision/ladder_test.exs`
- `projects/orchestrator/lib/workshop/decision/llm_last.ex`
- `projects/orchestrator/lib/workshop/pipeline/runner.ex`
- `projects/orchestrator/test/workshop/decision/llm_last_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S12:AC-n`. |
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
