---
kind: intent
id: AH-I000            # AH-I<nnn>
title: ""
state: open            # open | aligning | active | done | dropped
priority: 2            # 1 (highest) to 4
requested_at: YYYY-MM-DD
source: ""             # where it came from: "owner chat, YYYY-MM-DD" or "handoff <name>"
milestones:            # only groups SPECs, for the progress summary
  - id: M1
    title: ""
    specs: []          # SPEC ids
updated: YYYY-MM-DD
---

# <title>

> Read with the repo's general intent, the `pause` key and the secrets rule
> ([intents/README.md](../README.md#leia-junto)).

## Goal
<!-- One or two sentences, in the owner's words. -->

## For whom
<!-- Who uses the result. -->

## Context
<!-- Where things stand today, with links to code, docs and evidence. -->

## Done when
<!-- Verifiable, with a number where possible. Each one names the SPEC that covers it. -->
- [ ] 

## Gates
<!-- Commands or jobs that prove done; where they run (cloud | mac). -->
| Gate | Command or job | Where | Limit |
|---|---|---|---|

## Constraints
<!-- Repo rules, flags, budget, what must not break. -->

## Non-goals

## Assumptions
<!-- What is assumed without having been checked. -->

## Open questions
<!-- No SPEC is approved while a question here has no answer with evidence. -->
| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|

## SPECs
| SPEC | Title | State | Depends on |
|---|---|---|---|
