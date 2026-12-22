---
kind: spec
id: AH-I003-S10
intent: AH-I003
milestone: B3
title: "Evolution report linked to runs (H60 T04)"
state: draft
priority: 3
depends_on: [AH-I002-S04]
needs_mac: false
draft: S10-evolution-report.draft.md
source: docs/apps/hkit/specs/SPEC-H60-project-evolution-loop.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I003-S10 — Evolution report linked to runs (H60 T04)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H60-project-evolution-loop`](../../docs/apps/hkit/specs/SPEC-H60-project-evolution-loop.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

A proposal without a run id cannot be checked.

## Current state (evidence)

- `evolution.py` already refuses to run without `--once` and writes a report-only file.
- It reads run folders, not goal run records, and the report has no measured/unmeasured label.

## Scope

In:
- Read goal run records; each finding and draft lists run ids and evidence.
- Mark each effect `measured` or `unmeasured`.

Out:
- A daemon; edits to the core; opening issues.

## Done when

- [ ] **AC-1** Every finding and draft carries evidence and, when it exists, run ids.
- [ ] **AC-2** An effect without a before and after value is `unmeasured`.
- [ ] **AC-3** Without `--once` the command exits non-zero.
- [ ] **BC** Boundary check: the real command runs on this repo.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd data-ml && TMPDIR=$(mktemp -d) uv run pytest -q tests/test_evolution_report.py)
# AC-2
(cd data-ml && TMPDIR=$(mktemp -d) uv run pytest -q tests/test_evolution_report.py)
# AC-3
(cd data-ml && TMPDIR=$(mktemp -d) uv run pytest -q tests/test_evolution.py tests/test_evolution_report.py)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I003-S10:AC-$n" -- \
  data-ml/tests/test_evolution_report.py \
  data-ml/tests/test_evolution_real.py \
  data-ml/tests/test_evolution.py || exit 1; done
# BC
(cd data-ml && EVOLUTION_REAL=1 TMPDIR=$(mktemp -d) uv run pytest -q tests/test_evolution_real.py)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the report parses and every effect is labelled |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **medium**.
- 1 slice(s), the largest about 260 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `data-ml/src/hkit_data/evolution.py`
- `data-ml/src/hkit_data/evolution_report.py`
- `data-ml/tests/test_evolution_report.py`
- `data-ml/tests/test_evolution_real.py`
- `data-ml/tests/test_evolution.py`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S10:AC-n`. |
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
