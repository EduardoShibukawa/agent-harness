---
kind: spec
id: AH-I004-S06
intent: AH-I004
milestone: C2
title: "Real pipeline stages with a baseline (H74 T04)"
state: draft
priority: 2
depends_on: [AH-I004-S05, AH-I002-S08]
needs_mac: true
draft: S06-pipeline-stages.draft.md
source: docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I004-S06 — Real pipeline stages with a baseline (H74 T04)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H74-workshop-v2-owner-layer`](../../docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

INTENT to BASELINE must be one path that stops when a stage fails.

## Current state (evidence)

- `Pipeline.Registry` has no registered stage and no caller; `Pipeline.Baseline` only compares two numbers in memory.
- `Workshop.ModelProfiles.select/1` returns its own input.

## Scope

In:
- Six stages over existing modules: intent contract, design packet, tasks, `Pipeline.Judge`, AC verifier, baseline.
- Baseline stored on the first real run; any later drop fails.
- Model profile from the hkit catalog, or a local table when hkit is absent.

Out:
- The decision ladder (S12); new judge logic.

## Done when

- [ ] **AC-1** A missing, failed or escalated stage stops the run and is in the event log.
- [ ] **AC-2** The first run seeds the baseline; a drop fails; an edited baseline file fails.
- [ ] **AC-3** The chosen model, tier and profile are recorded, and local comes first.
- [ ] **BC** Boundary check: a small SPEC of this repo runs through all stages with the real judge and verifier.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/pipeline/stages_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/pipeline/baseline_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/model_profiles_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S06:AC-$n" -- \
  projects/orchestrator/test/workshop/pipeline/stages_test.exs \
  projects/orchestrator/test/workshop/pipeline/baseline_test.exs \
  projects/orchestrator/test/workshop/model_profiles_test.exs || exit 1; done
# BC
(cd projects/orchestrator && CAVACO_LIVE=1 TMPDIR=$(mktemp -d) mix test --only pipeline_live)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | mac | the run ends in PASS or a named stage, never in a stub verdict |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/pipeline/stages.ex`
- `projects/orchestrator/lib/workshop/pipeline/registry.ex`
- `projects/orchestrator/lib/workshop/pipeline/runner.ex`
- `projects/orchestrator/test/workshop/pipeline/stages_test.exs`
- `projects/orchestrator/lib/workshop/pipeline/baseline.ex`
- `projects/orchestrator/lib/workshop/model_profiles.ex`
- `projects/orchestrator/test/workshop/pipeline/baseline_test.exs`
- `projects/orchestrator/test/workshop/model_profiles_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S06:AC-n`. |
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
