---
name: hkit-review
description: Use when auditing another model's slice against the Gate 0/1/2 validator rubric.
---

# Review — Gate 0/1/2 Rubric Verdict

> Clean context, distinct model family from implementer. Default verdict is `FAIL` until evidence proves `PASS`.

## 1. Load the rubric
Read `templates/validator_rubric.md` in full before looking at the diff.

## 2. Gate 0 — Subtraction & Integrity (blocking)
- Any new file/helper/wrapper foldable without an I/O boundary → `FAIL`.
- No zombie fallbacks or dangling imports after deletions.
- No tests deleted, skipped, or weakened.

## 3. Gate 1 — Scope, Budget & Depth (blocking)
- Non-goals respected; read-only repos (`alti`, `opencode.db`, host Bronze) untouched.
- Files/LOC within budget; modules deeper, not fragmented.
- No unapproved `# noqa`, `# type: ignore`, `#[allow(...)]`, or silent fallbacks.

## 4. Gate 2 — Real Behavioral Test Value (blocking)
- Tests hit public contracts against real state; no internal mocks/change-detectors.
- Mutation sanity: flipping the primary branch breaks at least one test.

## 5. Independently verify
```
hkit verify --diff --ratchet --layer all
hkit intel --impact --repo .
```

## 6. Emit the verdict
Emit a `validation_verdict` JSON validated against `schemas/validation_verdict.schema.json`:
- `gate` = `G0` | `G1` | `G2`; `verdict` = `PASS` | `FAIL` | `NEEDS_CHANGES`.
- `findings` carry `code`, `severity` (info|warn|error), `path`, `line`, `message`.
- `evidence_refs` (≥1) cite commands and file lines; set `scope_ok` / `slop_budget_ok` from Gates 0/1.
