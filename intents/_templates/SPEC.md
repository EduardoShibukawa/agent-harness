---
kind: spec
id: AH-I000-S01
intent: AH-I000
milestone: M1
title: ""
state: draft           # draft | questions | judging | aligned | approved | running | blocked | done | dropped
exec: duet             # duet | claude | opencode | antigravity | any (who may run it)
priority: 2            # 1 (highest) to 4
depends_on: []         # SPEC ids that must be done first
needs_mac: false       # true when a gate runs on the Mac runner
draft: S01-<slug>.draft.md
source: null           # path of the SPEC-Hnn when it lives in docs/.../specs/
approval:              # the owner's own words, or the judge rule (README, "Approval")
  by: null             # owner | coordinator (judge rule: owner_only false, owner_decision none)
  at: null
  spec_hash: null      # sha256 of the SPEC and DRAFT text (command in the README)
  evidence: null       # chat:<message id> | commit:<sha> | run:<Spec judge run id>
  quote: null          # the owner's words (by: owner)
  rule: null           # by: coordinator: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEH36x7UavzaiGUKWWVJtES8
judge:                 # written by the executor from the judge run, never by the author
  verdict: null        # blocked | adjust | ready_with_caveats | ready
  owner_decision: null # money | config | secrets | mac | architecture | product | unsure | none
  family: null         # must differ from the author's family
  model: null          # the model the run used
  rubric: null         # "RUBRIC v3 §C"
  spec_hash: null      # hash of the judged text
  at: null
  findings: null       # link to the PR comment, which links the run
owner_only: false      # true for any of the six owner categories, or in doubt (README, "Approval")
pr: null               # PR link while running
updated: YYYY-MM-DD
---

# <id> — <title>

## Why
<!-- Which done criterion of the INTENT this SPEC covers. -->

## Scope
<!-- In: what it delivers. Out: what it leaves, and which SPEC covers it. -->

## Done when
<!-- Each criterion as `- [ ] **AC-n** ...`, provable by a command in the Verifier block.
At least one `- [ ] **BC-n** ...` boundary check calls the real process, API or model. -->
- [ ] **AC-1**
- [ ] **BC-1**

## Verifier
<!-- Commands that prove each AC and BC; every id above appears here. Assert test names,
use a private TMPDIR, and fail on a skipped or missing test. -->
```sh
# AC-1
# BC-1
```

## Gates
| Gate | Command or job | Where | Passes when |
|---|---|---|---|

## Decision (A/B)
<!-- When there is a measure: what A and B are, repetitions, the metric that decides, the
regression that blocks. The final decision goes in the PR with the numbers and run links. -->

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 2.

<!-- The line above must match the front matter (the pre-check compares them). Then the SPECs
and open PRs this one needs or collides with, and the order. -->

## Size and risk

- Risk class: **<low | medium | high | critical>**.
- <n> slices, the largest about <n> diff lines (limit 300, tests included).

Touch files:

- `path/to/file`

## Risks and rollback
| Risk | What limits it |
|---|---|

Rollback: <how to revert>.

## Questions for the owner
<!-- Every question gets an answer, evidence and the section that now carries it before the
SPEC goes to `judging`. Evidence: `chat:<id>, "<the owner's exact words>"` or a PR comment URL
that starts `ANSWER <spec-id> Q<n>:`, then the words. -->
| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | | (a) ; (b) | | | chat:<id> or comment URL, then "the owner's exact words" | section or AC |
