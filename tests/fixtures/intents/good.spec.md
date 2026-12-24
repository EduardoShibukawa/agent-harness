---
kind: spec
id: AH-I900-S01
intent: AH-I900
milestone: F1
title: "Fixture: the doctor command prints JSON"
state: judging
exec: duet
priority: 2
depends_on: []
needs_mac: false
draft: good.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
judge:
  verdict: null
  family: null
  model: null
  rubric: null
  spec_hash: null
  at: null
  findings: null
owner_only: false
pr: null
updated: 2026-12-22
---

# AH-I900-S01 — The doctor command prints JSON

> Test fixture for the SPEC pre-check and judge (AH-I006-S01). Nothing here runs.

## Why

Covers the only done criterion of AH-I900, the flag the owner asked for: scripts read the result
of `hkit doctor` without parsing its human text.

## Scope

In:

1. `hkit doctor --json` prints one JSON object with `ok` (boolean) and `checks` (a list of
   `{name, ok, detail}`), and exits with the same code as without the flag.
2. The JSON follows the existing `schemas/doctor_report.schema.json`, which does not change.

Out:

- Changing which checks `hkit doctor` runs.
- Colour or layout of the human output.

## Done when

- [ ] **AC-1** `hkit doctor --json` on a healthy fixture repo prints JSON that validates
      against the schema, with `ok: true`, and exits 0.
- [ ] **AC-2** On a fixture repo with no config, the JSON has `ok: false`, the failing check
      is named `config`, and the exit code is 2, the same as without `--json`.
- [ ] **BC-1** Boundary check, the real binary built from this tree: the two cases above run as
      separate processes, not as library calls.

## Verifier

Run from the repo root in bash. Every command must exit 0.

```sh
cargo build -q -p hkit-cli || exit 1
# AC-1 BC-1
./target/debug/hkit doctor --json --repo tests/fixtures/doctor/healthy > /tmp/d.json || exit 1
bunx ajv validate -s schemas/doctor_report.schema.json -d /tmp/d.json || exit 1
jq -e '.ok == true' /tmp/d.json || exit 1
# AC-2 BC-1
./target/debug/hkit doctor --json --repo tests/fixtures/doctor/no-config > /tmp/e.json; test $? -eq 2 || exit 1
jq -e '.ok == false and any(.checks[]; .name == "config" and .ok == false)' /tmp/e.json || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above | cloud | every command exits 0 |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 2.

- No other SPEC or open PR touches `hkit doctor`.

## Size and risk

- Risk class: **low**.
- 2 slices, the largest about 120 diff lines.

Touch files:

- `crates/hkit-cli/src/main.rs`
- `tests/fixtures/doctor/healthy/.harness/config.yaml`

## Risks and rollback

| Risk | What limits it |
|---|---|
| A script relies on the human text | The human output does not change; JSON is opt-in |

Rollback: revert the PR; the flag disappears and nothing else depends on it.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | Should the exit code change with `--json`? | (a) same code; (b) always 0 | (a), so scripts can still rely on the exit code | (a) same code | chat:cmsg_01FixtureGoodQ1, "pode ser o mesmo código" | Scope 1, AC-2 |
