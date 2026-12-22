---
kind: draft
spec: AH-I004-S06
updated: 2026-12-22
---

# DRAFT of AH-I004-S06

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Stage modules and runner | AC-1 | ~290 | cloud | — |
| 2 | Baseline store and model profiles | AC-2, AC-3 | ~270 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | mac | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/pipeline/stages.ex`, `projects/orchestrator/lib/workshop/pipeline/registry.ex`, `projects/orchestrator/lib/workshop/pipeline/runner.ex`, `projects/orchestrator/test/workshop/pipeline/stages_test.exs`
- **2:** `projects/orchestrator/lib/workshop/pipeline/baseline.ex`, `projects/orchestrator/lib/workshop/model_profiles.ex`, `projects/orchestrator/test/workshop/pipeline/baseline_test.exs`, `projects/orchestrator/test/workshop/model_profiles_test.exs`
