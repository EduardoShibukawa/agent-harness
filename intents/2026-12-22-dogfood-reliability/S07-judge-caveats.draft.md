---
kind: draft
spec: AH-I002-S07
updated: 2026-12-22
---

# DRAFT of AH-I002-S07

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Judge identity, packet check, stderr and docs | AC-1 to AC-4 | ~260 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/pipeline/judge.ex`, `projects/orchestrator/lib/mix/tasks/workshop.demo.ex`, `projects/orchestrator/test/workshop/pipeline/judge_test.exs`, `projects/orchestrator/test/workshop/demo_test.exs`, `docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md`, `docs/INDEX.md`, `docs/status/ESTADO-ATUAL.md`
