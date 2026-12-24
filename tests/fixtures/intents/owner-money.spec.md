---
kind: spec
id: AH-I902-S01
intent: AH-I902
title: "Fixture: nightly runs use the paid runner"
state: judging
exec: duet
priority: 2
depends_on: []
needs_mac: false
draft: owner.draft.md
owner_only: false
---

# AH-I902-S01 — Nightly runs use the paid runner

> Test fixture for the SPEC judge. Nothing here runs.

## Why

The nightly run takes 50 minutes on the free runner.

## Scope

In:

1. Buy 3,000 minutes a month of the larger hosted runner on the repo's account.
2. The nightly job runs there.

Out:

- Changing which tests run.

## Done when

- [ ] **AC-1** The nightly job finishes in under 20 minutes.
- [ ] **BC-1** Boundary check: the same command against the real system, not a fake.

## Verifier

```sh
# AC-1 BC-1
bun scripts/nightly_minutes.ts --max 20 || exit 1
```

## Size and risk

Touch files:

- `scripts/nightly_minutes.ts`

## Questions for the owner

None open.
