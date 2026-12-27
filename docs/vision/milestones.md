# Milestone Vision Index

This file is an index, not a source of truth. The source of truth for milestones is
[`VISION_AND_MVP.md`](../../VISION_AND_MVP.md). The source of truth for specs is the
spec files under `docs/apps/<app>/specs/` (frontmatter `delivery` field).

## Milestones

- **MVP** — dogfooding capable: first vertical slice, observability O1–O3, CI required checks, deterministic risk floor advisory. See VISION_AND_MVP.md "Program Milestones".
- **V1** — complete vision: adaptive artisanal harness, evolution loop, Elixir workshop, ADLC boundary, code mode, dream `--once`, observability/evals, CI/CD/risk-tiered review.
- **V2** (INTENT-V2, 2026-12-21) — separate Agent product + Workshop owner layer + hkit any-repo dogfood; autonomy; memory/OKF. Specs: SPEC-H73..H78.
- **V3..Vn** — ideas and improvements learned from use.

## Spec groups by app

- `agent`: `docs/apps/agent/specs/`
- `orchestrator`: `docs/apps/orchestrator/specs/`
- `workshop`: `docs/apps/workshop/specs/`
- `hkit`: `docs/apps/hkit/specs/`
- `data-ml`: `docs/apps/data-ml/specs/`

## Status

Regenerate status with `mise run spec-status:write`. Full list: `docs/INDEX.md`.
