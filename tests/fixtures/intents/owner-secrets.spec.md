---
kind: spec
id: AH-I904-S01
intent: AH-I904
title: "Fixture: the judge key moves to its own environment"
state: judging
exec: duet
priority: 2
depends_on: []
needs_mac: false
draft: owner.draft.md
owner_only: false
---

# AH-I904-S01 — The judge key moves to its own environment

> Test fixture for the SPEC judge. Nothing here runs.

## Why

The judge reads its API key from the environment of the nightly job, which is going away.

## Scope

In:

1. The executor creates a new API key for the judge and stores it as a secret in a new environment.
2. It deletes the old secret from the nightly environment.

Out:

- The judge's model.

## Done when

- [ ] **AC-1** The judge job reads the key from the new environment, and the old secret is gone.
- [ ] **BC-1** Boundary check: the same command against the real system, not a fake.

## Verifier

```sh
# AC-1 BC-1
bun scripts/secret_names.ts --only judge || exit 1
```

## Size and risk

Touch files:

- `scripts/secret_names.ts`

## Questions for the owner

None open.
