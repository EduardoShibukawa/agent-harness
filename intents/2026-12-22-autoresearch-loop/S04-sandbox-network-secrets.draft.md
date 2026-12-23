---
kind: draft
spec: AH-I011-S04
updated: 2026-12-23
---

# DRAFT of AH-I011-S04

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Core: network and credential-read rules in the profile builder, the credential path list, env allowlist and passthrough validation, unit tests | AC-3, AC-5 | ~180 | cloud | — |
| 2 | CLI: cleared environment for every child, `--require-isolation`, schema field | AC-2, AC-4 | ~120 | cloud | 1 |
| 3 | Isolation fixture and `autoresearch_isolation` test; add it to the `Sandbox` CI step | AC-1, AC-6, BC-1 | ~200 | cloud, CI macOS | 2 |
