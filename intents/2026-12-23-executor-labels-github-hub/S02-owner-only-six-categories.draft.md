---
kind: draft
spec: AH-I014-S02
updated: 2026-12-23
---

# DRAFT of AH-I014-S02

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | `owner_decision` in the judge schema, prompt and result, with tests | AC-3 passes | ~180 | cloud | S01 done |
| 2 | The rule in `spec_check.ts`; six category fixtures and the `unsure` case; self-test over them | AC-1, AC-2 pass | ~280 | cloud | 1 |
| 3 | Definition in README; RUBRIC, EXECUTOR and template text; SPEC to `done` after the judge run | AC-4, BC-1 | ~90 | cloud | 2 |
