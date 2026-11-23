---
name: review
description: Independent Evaluator Prompt Contract for reviewing changes using behavioral, property, and runtime evidence instead of source-text grep.
---
# Independent Evaluator Prompt Contract (`GOV-004 §3.3.2`)

When acting as an independent reviewer or evaluation wave on `alti`:

1. **Mandatory Gate Execution:** Run `make pre-merge` (or `node --experimental-strip-types harness/hooks/pre-merge.ts`) and inspect actual exit codes and output.
2. **State & Behavioral Evidence:** Inspect `python harness/scripts/statechart.py` and `python harness/scripts/verify.py --fast` / `--browser` outputs, `tests/property/test_all_customers_invariants.py`, and `tests/property/test_state_machines.py`. `--fast` now also runs `make web-check` (React/Vite tsc + biome + vitest); a green result requires both the legacy DOM gates and the web gates.
3. **Zero Source-Grep Reviews:** **FORBIDDEN** to approve or reject a UI/routing fix based on source-text `grep`. Assert behavioral DOM events, HTTP responses, SQLite ledger triggers, and invariants.
4. **Trust-Loop Ledger Check:** Confirm `python harness/scripts/reflect.py check` passes and any new defect class is promoted to a deterministic test/lint rule in `harness/governance/feedback_ledger.jsonl`.
5. **Non-Negotiable Invariants:** Verify `data/` is unmodified (`ATR-D01`), zero hardcoded secrets, strict `X-Customer-Id` tenant isolation, append-only SQLite WAL ledgers (`BEGIN IMMEDIATE`, `RAISE(ABORT)` triggers), and mandatory HITL approval.

## PR #22 Delivery Checklist (container / deploy / tracing changes)

When the change touches containers, deploy manifests, tracing or ETL stages, also run the offline PR #22
delivery contracts — they are fast, offline, and part of `harness/hooks/pre-push.ts`:

- `pytest -q tests/test_container_contracts.py` — multi-stage `Dockerfile` targets, pinned digests, numeric `USER`, allowlist `.dockerignore` (no `data/`).
- `pytest -q tests/test_deploy_manifests.py` — Kustomize overlay render, hardening, Argo CD image overrides, Argo Workflows contracts.
- `pytest -q tests/test_tracing.py` — span attributes only through `common/tracing.py`, no secrets on spans.
- `pytest -q tests/integration/test_etl_stages.py` — the staged publish is gated by a content-bound receipt.
- `make docker-lint` — `hadolint` on the multi-stage `Dockerfile` (`ATR-K01`).
- `python scripts/verify_preprod.py` (or `make verify-preprod`) — **only** when the change actually alters
  container/deploy/tracing behavior; it needs a live split-mode preprod and asserts `ATR-T01..T04`.

## `cross_phase_contract_mismatch` Across Parallel Workers

Parallel workers can each be locally correct while their contracts disagree. Explicitly check that an
earlier phase's contract still matches the later phase that consumes it:

- **Schema / persistence:** column names, types, nullability, ledger columns and append-only triggers.
- **API shape:** request/response JSON, `X-Customer-Id` handling, HTTP status codes, split-mode parity.
- **UI contract:** CSS tokens, component state names (`pending_approval`, `budgetBlocked`), blocks/1 documents.
- **Routing contract:** the parse-once `Frame` fields and the `D01`–`D16` decision-table rows.
- **Delivery contract:** image tags/digests, probe paths, env vars and volume mounts between phases.

Any mismatch is a **blocking finding**, not a nit.

## Web UI (React/Vite, `UI_IMPL=web`)

When reviewing changes to the web workspace:

- Require `make web-check` (tsc + biome + vitest) — this is wired into pre-commit, pre-push, pre-merge,
  `make test-all`, and `verify.py --fast`.
- For behavioral shell coverage run `make e2e-ui E2E_GREP=@shell` against a running `make run`
  (the `web/e2e/shell.spec.ts` `@shell` tag). For the four-viewport visual pass use
  `python harness/scripts/verify.py --browser --ui web`.
- Check the legacy↔web **parity contract** (CSS tokens, `pending_approval` / `budgetBlocked` state names,
  blocks/1 document shape, exact cents/currency, no leaked `cus_*`/invoice IDs) as a cross-phase contract
  mismatch; a divergence is a blocking finding.

## Wave Orchestration Validator Duties

- Run `python harness/scripts/orchestrate.py check-diff --plan <plan.json> --worker <id>` for every returning
  worker: a changed file outside `owns` (or any `data/` change) rejects the wave.
- Verify the wave plan was validated (`validate-plan` exit `0`) and that routing came from measured
  `check-quotas`, not from habit.
- **Promote recurring defect classes:** a defect seen twice becomes a deterministic test or lint rule; a
  hotspot (`N >= 3` point-fixes for one `(module, root_cause_class)`) forces an `arch_refactor` or
  `lint_rule`. Record the promotion in `harness/governance/feedback_ledger.jsonl` with an `enforced_by` target
  that `harness/scripts/reflect.py check --strict` verifies.

## 6-Dimension Visual Evaluation Rubric (UI changes)

For any UI change, capture the four viewports (`1440x900`, `1280x800`, `390x844`, `375x812`) with
`python harness/scripts/verify.py --browser` and score each dimension as **PASS / FINDING / BLOCKER**:

1. **Visual Hierarchy & ARQ-003 Fidelity** — the design intent survives: clear primary action, correct
   information order, no decorative noise competing with the collector's task.
2. **Layout & 4-Viewport Alignment** — no clipping, overlap, horizontal scroll or orphaned controls at any
   of the four widths; density adapts instead of merely shrinking.
3. **Contrast & A11y** — readable contrast, focus visibility, labeled controls, and an accessible snapshot
   that names the interactive elements.
4. **State Completeness** — every state renders: empty, loading, error, `pending_approval`, approved,
   rejected, `budgetBlocked`, and long-content overflow.
5. **Domain Trust & Zero IDs** — exact cents/currency, human dates, no `cus_*`/invoice IDs or internal
   tokens leaked into the collector-facing surface.
6. **CSP/Budget/Trace Integrity** — self-only CSP holds, no third-party assets, zero model cost on Gold
   reads, and the trace still records the turn (`ATR-T02`).

Report a verdict (`APPROVE` / `REQUEST_CHANGES`) naming the dimensions you exercised and the evidence you
executed — never a source-text impression.
