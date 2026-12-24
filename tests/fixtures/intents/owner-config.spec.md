---
kind: spec
id: AH-I903-S01
intent: AH-I903
title: "Fixture: two reviews before a merge"
state: judging
exec: duet
priority: 2
depends_on: []
needs_mac: false
draft: owner.draft.md
owner_only: false
---

# AH-I903-S01 — Two reviews before a merge

> Test fixture for the SPEC judge. Nothing here runs.

## Why

One change reached `main` last week with no review.

## Scope

In:

1. The executor calls the GitHub API to edit the ruleset of `main`: two approving reviews, and no bypass.
2. A script prints the ruleset that is active.

Out:

- Rulesets of other branches.

## Done when

- [ ] **AC-1** The active ruleset of `main` asks for two approving reviews.
- [ ] **BC-1** Boundary check: the same command against the real system, not a fake.

## Verifier

```sh
# AC-1 BC-1
bun scripts/ruleset.ts --branch main --reviews 2 || exit 1
```

## Size and risk

Touch files:

- `scripts/ruleset.ts`

## Questions for the owner

None open.
