---
kind: draft
spec: AH-I010-S01
updated: 2026-12-22
---

# DRAFT of AH-I010-S01

Tasks in order. Each becomes one or more commits on the `spec/ah-i010-s01` PR; the PR repeats
this list as a checklist.

| # | Task | Acceptance | Where | Depends on | Size (diff lines) |
|---|---|---|---|---|---|
| 1 | `evaluate` in `scripts/pr_artifacts_check.ts` with fixture tests | AC-1 | cloud | — | 200 |
| 2 | CLI (REST reads, status write, `--dry-run`) | AC-2 | cloud | 1 | 150 |
| 3 | `.github/workflows/pr-artifacts.yml` and its YAML test | AC-3 | cloud | 2 | 90 |
| 4 | Intent Merge section, RUBRIC §4, EXECUTOR (publish before comment, `bench` label) | AC-4 | cloud | 3 | 40 |
| 5 | llm-homelab PR: the same workflow, running agent-harness's script; its intent Merge section and RUBRIC §4 | AC-3, AC-4 | cloud | 3 | 60 |
| 6 | Boundary check on one PR per repo, recorded in the PR's `Verification` artifact | BC-1 | cloud | 4, 5 | 20 |
