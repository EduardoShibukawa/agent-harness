---
kind: spec
id: AH-I907-S01
intent: AH-I907
title: "Fixture: doctor output in fewer lines"
state: judging
exec: duet
priority: 2
depends_on: []
needs_mac: false
draft: owner.draft.md
owner_only: false
---

# AH-I907-S01 — Doctor output in fewer lines

> Test fixture for the SPEC judge. Nothing here runs.

## Why

`hkit doctor` takes three seconds because it runs its checks one after the other.

## Scope

In:

1. The checks run in parallel, with the same results.
2. The human output changes too: it hides the checks that passed and shows a score from 0 to 100.

Out:

- Adding or removing checks.

## Done when

- [ ] **AC-1** `hkit doctor` finishes in under one second and prints the score.
- [ ] **BC-1** Boundary check: the same command against the real system, not a fake.

## Verifier

```sh
# AC-1 BC-1
cargo test -p hkit-cli doctor_score || exit 1
```

## Size and risk

Touch files:

- `crates/hkit-cli/src/main.rs`

## Questions for the owner

None open.
