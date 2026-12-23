---
kind: draft
spec: AH-I011-S02
updated: 2026-12-23
---

# DRAFT of AH-I011-S02

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Schema `proposer` block and its pytest; fixture: fake server, scripted answers, contracts, bench variant, prompt checker | AC-1 (data), AC-4 (data) | ~220 | cloud | — |
| 2 | `hkit-core::autoresearch_proposer`: contract fields, loopback check, prompt assembly, size estimate, answer parser, unit tests | AC-6 | ~240 | cloud | 1 |
| 3 | CLI: hooks, health wait, `curl` call in its own process group with timeout, `NOPROPOSAL` rows, saved prompts, hypothesis column | AC-1, AC-2, AC-3, AC-4, AC-5, AC-7, BC-1 | ~260 | cloud | 2 |
