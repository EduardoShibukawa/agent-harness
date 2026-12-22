---
kind: spec
id: AH-I003-S02
intent: AH-I003
milestone: B1
title: "UX recipe with a real page (H66 T06)"
state: draft
priority: 3
depends_on: [AH-I003-S01]
needs_mac: false
draft: S02-ux-recipe.draft.md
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

# AH-I003-S02 — UX recipe with a real page (H66 T06)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H66-acceptance-criteria-and-verification-recipes`](../../docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Closes AC-6 of SPEC-H66 with a real screenshot instead of a fixture.

## Current state (evidence)

- `data-ml/src/hkit_data/verify_ui.py` checks traces, structure and pixels; one test cites `SPEC-H66:AC-6`.
- The file has 694 lines, near the 750 limit, so new code goes to a new module.

## Scope

In:
- A feature map input: journey, steps and the evidence each step needs.
- A run fails when a journey step has no screenshot or accessibility result.

Out:
- A live web service in CI; a web UI for the Workshop.

## Done when

- [ ] **AC-1** A journey step without evidence fails by name.
- [ ] **AC-2** The visual verdict is schema-checked and never overrides a failed deterministic check.
- [ ] **BC** Boundary check: a real browser opens a static HTML page built by the test.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd data-ml && TMPDIR=$(mktemp -d) uv run pytest -q tests/test_verify_ui_journey.py)
# AC-2
(cd data-ml && TMPDIR=$(mktemp -d) uv run pytest -q tests/test_verify_ui_journey.py tests/test_verify_ui.py)
# Every AC is cited by a test (L1)
for n in 1 2; do git grep --untracked -q "AH-I003-S02:AC-$n" -- \
  data-ml/tests/test_verify_ui_journey.py \
  data-ml/tests/test_verify_ui_live.py || exit 1; done
# BC
(cd data-ml && UI_LIVE=1 TMPDIR=$(mktemp -d) uv run pytest -q tests/test_verify_ui_live.py)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | a real screenshot exists and the journey passes; removing one step fails it |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **medium**.
- 1 slice(s), the largest about 270 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `data-ml/src/hkit_data/verify_ui_journey.py`
- `data-ml/tests/test_verify_ui_journey.py`
- `data-ml/tests/test_verify_ui_live.py`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S02:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- The browser is an extra download. With `UI_LIVE=1` its absence is a failure, not a skip.
- Additive change; revert the PR to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
