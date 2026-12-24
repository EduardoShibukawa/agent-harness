---
kind: spec
id: AH-I908-S01
intent: AH-I908
title: "Fixture: one module for the doctor checks"
state: judging
exec: duet
priority: 2
depends_on: []
needs_mac: false
draft: owner.draft.md
owner_only: false
---

# AH-I908-S01 — One module for the doctor checks

> Test fixture for the SPEC judge. Nothing here runs.

## Why

The doctor checks are spread over three files.

## Scope

In:

1. The checks move into one module. Two helpers become `pub`, so the CLI crate can call them.
2. Whether other repos may rely on those helpers is not decided.

Out:

- The output of `hkit doctor`.

## Done when

- [ ] **AC-1** The existing doctor tests pass with the checks in one module.
- [ ] **BC-1** Boundary check: the same command against the real system, not a fake.

## Verifier

```sh
# AC-1 BC-1
cargo test -p hkit-cli doctor || exit 1
```

## Size and risk

Touch files:

- `crates/hkit-core/src/doctor.rs`

## Questions for the owner

None open.
