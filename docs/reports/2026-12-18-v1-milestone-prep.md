# V1 milestone prep — 2026-12-18

MVP first slice is merged to `main` (PR #58, merge commit `1092f948`).

## V1 scope (from VISION_AND_MVP.md)
Complete SPEC-H59..H66 and ADR-H07..H12: adaptive artisanal per-repo harness
(profiles, skills, rules, hooks/guardrails), evolution loop, Elixir workshop,
ADLC boundary, code mode, dream `--once`, observability/evals, CI/CD/risk-tiered
review, setup, docs role, acceptance recipes/DoD.

## Owner escalations still open
1. GitHub Pro or public repo for required checks.
2. Orca-terminal sandbox escape note (§8 of handoff).
3. Code mode outside the shim (Orca terminal / launchd).

## Next coordinator actions
- Keep specs H59-H66 as `draft` until each slice merges; flip to `active` only after owner approval.
- Start V1 with the first proven pain from MVP dogfooding; no slice without evidence.
- Run `mise run test-all` and `hkit verify --diff --ratchet --layer all` before every merge.
