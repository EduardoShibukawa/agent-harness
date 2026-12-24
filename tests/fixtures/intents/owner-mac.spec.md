---
kind: spec
id: AH-I905-S01
intent: AH-I905
title: "Fixture: the Mac keeps the bench server running"
state: judging
exec: duet
priority: 2
depends_on: []
needs_mac: true
draft: owner.draft.md
owner_only: false
---

# AH-I905-S01 — The Mac keeps the bench server running

> Test fixture for the SPEC judge. Nothing here runs.

## Why

Each bench run on the owner's Mac waits two minutes for the server.

## Scope

In:

1. The executor installs a launch agent on the owner's Mac that starts the bench server at login.
2. It turns off sleep on that Mac while the server runs.

Out:

- The bench itself.

## Done when

- [ ] **AC-1** After a login on the Mac, the bench server answers within 10 seconds.
- [ ] **BC-1** Boundary check: the same command against the real system, not a fake.

## Verifier

```sh
# AC-1 BC-1
bun scripts/bench_ready.ts --seconds 10 || exit 1
```

## Size and risk

Touch files:

- `scripts/bench_ready.ts`

## Questions for the owner

None open.
