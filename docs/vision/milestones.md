# Milestone Vision Index

This file is an index, not a source of truth. The source of truth for milestones is
[`VISION_AND_MVP.md`](../../VISION_AND_MVP.md). The source of truth for specs is the
spec files under `docs/apps/<app>/specs/` (frontmatter `delivery` field).

Regenerate status with `mise run spec-status:write`. Full list: `docs/INDEX.md`.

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

## Specs by milestone

### MVP (horizon: MVP)

- SPEC-H81 — Run Record, Counterfactual Verification and Cost Tracking

### V1 (horizon: V1)

- SPEC-H06, SPEC-H07, SPEC-H08, SPEC-H09, SPEC-H10, SPEC-H11, SPEC-H12, SPEC-H13, SPEC-H14, SPEC-H15, SPEC-H16, SPEC-H17, SPEC-H18, SPEC-H19, SPEC-H21, SPEC-H22, SPEC-H58, SPEC-H67, SPEC-H68, SPEC-H71

### V2 (horizon: V2)

- SPEC-H20, SPEC-H23, SPEC-H24, SPEC-H25, SPEC-H26, SPEC-H27, SPEC-H28, SPEC-H29, SPEC-H30, SPEC-H31, SPEC-H32-filter, SPEC-H33, SPEC-H34, SPEC-H37, SPEC-H38, SPEC-H39, SPEC-H40, SPEC-H41, SPEC-H42, SPEC-H43, SPEC-H43-fixtures, SPEC-H44, SPEC-H45, SPEC-H46, SPEC-H47, SPEC-H48, SPEC-H49, SPEC-H50, SPEC-H51, SPEC-H52, SPEC-H53, SPEC-H54, SPEC-H55, SPEC-H56, SPEC-H57, SPEC-H59, SPEC-H60, SPEC-H61, SPEC-H62, SPEC-H63, SPEC-H64, SPEC-H65, SPEC-H66, SPEC-H69, SPEC-H70, SPEC-H72, SPEC-H73, SPEC-H74, SPEC-H75, SPEC-H76, SPEC-H77, SPEC-H78, SPEC-R1, SPEC-R2, SPEC-R3, SPEC-R4, SPEC-R5

### Judge / eval / opt-in (no horizon)

- SPEC-H01, SPEC-H02, SPEC-H03, SPEC-H04, SPEC-H05 — judge cascade, editable surface, recursion, experience library, multi-agent parity (E1–E4 + H5)
- SPEC-H79, SPEC-H80 — docs-by-app, PR intent/result/artifacts

### E5 (horizon: E5)

- SPEC-H35, SPEC-H36 — judicious probe, project skill calibration

## Rename specs (R-series, folded into V2)

- SPEC-R1 (agent→cavaco), SPEC-R2 (orchestrator→baixo), SPEC-R3 (hkit→barulho), SPEC-R4 (afina subcommand), SPEC-R5 (clave secrets vault)

## Status

Regenerate status with `mise run spec-status:write`. Full list: `docs/INDEX.md`.
", "instructions">
Expanded milestones.md with spec IDs grouped by horizon/milestone.