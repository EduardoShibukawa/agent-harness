---
kind: draft
spec: AH-I007-S08
updated: 2026-12-22
---

# DRAFT of AH-I007-S08

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | `fallback_model` in `models.yaml` and the `check` rule, with tests | AC-2 passes | ~80 | cloud | S01 done |
| 2 | Fallback in `spec_judge.ts` and the health-reading step, with tests | AC-1, AC-3 pass | ~220 | cloud | 1 |
| 3 | Daily schedule in `spec-judge.yml`; EXECUTOR owner and health paragraphs; first scheduled run; SPEC to `done` | AC-4, BC-1 | ~90 | cloud | 2 |
