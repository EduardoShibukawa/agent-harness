---
kind: draft
spec: AH-I004-S12
updated: 2026-12-22
---

# DRAFT of AH-I004-S12

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Ladder, judge layer, audit | AC-1, AC-2 | ~290 | cloud | — |
| 2 | LLM layer and first use in the pipeline | AC-3 | ~230 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | mac | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/decision/ladder.ex`, `projects/orchestrator/lib/workshop/decision/policy.ex`, `projects/orchestrator/lib/workshop/decision/model.ex`, `projects/orchestrator/lib/workshop/decision/escalation.ex`, `projects/orchestrator/lib/workshop/decision/audit.ex`, `projects/orchestrator/test/workshop/decision/ladder_test.exs`
- **2:** `projects/orchestrator/lib/workshop/decision/llm_last.ex`, `projects/orchestrator/lib/workshop/pipeline/runner.ex`, `projects/orchestrator/test/workshop/decision/llm_last_test.exs`
