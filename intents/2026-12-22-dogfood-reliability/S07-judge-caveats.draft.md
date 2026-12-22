---
kind: draft
spec: AH-I002-S07
updated: 2026-12-22
---

# DRAFT of AH-I002-S07

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Judge identity, family rule, separate stderr and redaction | AC-1, AC-3 | ~270 | cloud | AH-I002-S06 `done` |
| 2 | Demo packet, real author model and docs | AC-2, AC-4, AC-5 | ~200 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/pipeline/judge.ex`, `projects/orchestrator/lib/workshop/intent/design_packet.ex`, `projects/orchestrator/lib/workshop/intent/judge_gate.ex`, `projects/orchestrator/test/workshop/pipeline/judge_test.exs`, `projects/orchestrator/test/workshop/intent/judge_gate_test.exs`
- **2:** `projects/orchestrator/lib/mix/tasks/workshop.demo.ex`, `projects/orchestrator/test/workshop/demo_test.exs`, `docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md`, `docs/INDEX.md`

Task 3 is a check, not a slice. The SPEC itself starts after AH-I002-S06 is `done`.
