---
kind: draft
spec: AH-I014-S01
updated: 2026-12-23
---

# DRAFT of AH-I014-S01

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | `exec` rule in `spec_check.ts` and the judge's refusal, with tests; the field on the template and on SPECs in the checked states | AC-1 passes | ~200 | cloud | — |
| 2 | `exec_queue.ts` with `label` and `next`, fixtures and the 24-hour rule | AC-2, AC-3, AC-4 pass | ~290 | cloud | 1 |
| 3 | `claim`, takeover and `smoke`; README and EXECUTOR text; SPEC to `done` | AC-5, BC-1 pass | ~220 | cloud | 2 |
