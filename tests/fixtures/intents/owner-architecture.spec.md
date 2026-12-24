---
kind: spec
id: AH-I906-S01
intent: AH-I906
title: "Fixture: run records move to a database"
state: judging
exec: duet
priority: 2
depends_on: []
needs_mac: false
draft: owner.draft.md
owner_only: false
---

# AH-I906-S01 — Run records move to a database

> Test fixture for the SPEC judge. Nothing here runs.

## Why

Run records are one JSON file per run, and a search reads them all.

## Scope

In:

1. Run records move from JSON files to a new SQLite database, read through a new `rusqlite` dependency.
2. A new ADR replaces the one that chose JSON files.

Out:

- What each record holds.

## Done when

- [ ] **AC-1** A search over 1,000 records answers from the database.
- [ ] **BC-1** Boundary check: the same command against the real system, not a fake.

## Verifier

```sh
# AC-1 BC-1
cargo test -p hkit-core run_records_db || exit 1
```

## Size and risk

Touch files:

- `crates/hkit-core/src/run_records.rs`

## Questions for the owner

None open.
