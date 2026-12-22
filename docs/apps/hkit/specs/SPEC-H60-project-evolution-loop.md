---
type: Spec
id: SPEC-H60
title: Project Evolution Loop — Local Proposals and Core Issue Drafts
description: "A per-project learning loop reads receipts, verification, hook denials, review findings and cost, classifies each recurring problem as project config or core defect, proposes local changes behind shadow/A-B and approval, and drafts a redacted core GitHub issue only with opt-in."
rag_index: false
tags: [spec, adaptive-harness, self-improvement, dream-loop, evidence]
related:
  - docs/architecture/ARQ-H03-adaptive-harness-intent.md
  - docs/specs/SPEC-H59-adaptive-project-harness.md
  - docs/adr/ADR-H02-harness-medallion-and-self-improvement-loop.md
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/specs/SPEC-H03-recursive-propose-probe-compose.md
  - docs/specs/SPEC-H04-experience-library-and-periodic-calibration.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-16T00:00:00Z
horizon: V2
adrs: [ADR-H02, ADR-H07]
status: active
delivery: partial
delivery_note: "T04 once-run report missing"
acs:
  AC-1: "The loop collects evidence from existing artifacts (receipts, verify results, hook denials, review findings, run logs, cost/tokens) and stores derived state only in .storage/."
  AC-2: "Each recurring finding is classified as project harness craft (config, conventions/rules, skills, thin hooks/guardrails, checks) or core defect, with the cited evidence; unclassified findings are reported, not auto-changed."
  AC-3: "Project changes are proposals: a readable diff to config/skills/rules/hook-guardrail config, run in shadow/A-B before enable, with approval and rollback; a proposal with a metric regression is rejected; safety-floor invariants cannot be weakened."
  AC-4: "Core defects produce a GitHub issue draft, never a code edit or PR: deduplicated, secret/PII redacted (Silver/Gold redaction via `redact_text`; HG-SECRET-ARGV only blocks secrets in argv), opt-in, and created only after owner approval."
  AC-5: "The loop runs as an explicit --once command or scheduled task, never as a daemon, and writes no stray .md outside docs/templates/skills."
  AC-6: "Every applied change or filed issue links to the evidence and run IDs that motivated it; the report states measured effect or marks it unmeasured."
---

# SPEC-H60 — Project Evolution Loop

> **Status:** Draft for review. No implementation yet.

## 1. Context

Existing `hkit` already has a dream/self-improvement loop and offline feature
calibration (`ADR-H02`, `hkit dream`, `SPEC-H03`, `SPEC-H04`, `SPEC-H36`), but it does not
close the per-project loop:

- per-project harness craft (config, skills, conventions/rules, thin hooks/guardrails) is not proposed from observed evidence;
- there is no path from a recurring project failure to a local guardrail/skill/rule change;
- core defects found in a project do not become structured, redacted GitHub issue drafts.

AI Engineer talks support the direction:
- [Building AI Systems that Ship](https://ai.engineer/talks/vy7o1g2iHY8-pruning-agent-skills.md):
  enforce with code, require hard evidence (hash of real output, not marker files), and
  treat every recurring failure as a bug in the harness; use a retro agent.
- [Harness Engineering](https://ai.engineer/talks/am_oeAoUhew-harness-engineering.md):
  turn recurring review feedback into durable guardrails.
- [Turning Agent Memory Into Skills That Work](https://ai.engineer/talks/XPj3mIKEtI4-turning-agent-memory-into-skills-that-work.md):
  distill memory into skills with grounding, coverage, coherence, review/versioning and
  drift checks.

## 2. Scope

In scope:
- Evidence collection for one project.
- Classification: project config/skill vs core defect.
- Proposal generation for project-local changes, shadow/A-B validation, approval and
  rollback.
- GitHub issue drafting for core defects with redaction, dedupe and opt-in.
- A short report per run with measured or explicitly unmeasured effects.

Non-goals:
- Automatic edits to `crates/` or the harness core.
- Automatic PRs or automatic issue creation without owner approval.
- A background daemon; `--once` runs or a scheduled Orca automation only.
- Sending repo data to external services without the user's configured model/provider.
- LoRA training in this spec (separate later phase; requires verified trajectory data and
  held-out evaluation).

## 3. Flow

1. **Collect:** read receipts, verify results, hook denials, loop-guard events, review
   findings and run logs/cost for the project. Store derived state under `.storage/`.
2. **Group:** group failures by mechanism (for example repeated false denial, missing
   hint, wrong test command, threshold too tight, core bypass).
3. **Classify:**
   - fits project config/skill/hint -> proposal;
   - matches core behavior -> core issue candidate;
   - unclear -> report only.
4. **Project proposal:** produce a small readable diff; run it in shadow/A-B with the
   feature toggles; record metrics; ask for approval; apply; keep rollback path.
5. **Core issue:** build a minimal reproduction, redact secrets/PII, dedupe against
   open/closed issues, show the draft to the owner; on approval open the issue through a
   configured token. The issue contains evidence, logs stripped of secrets, and the
   expected/actual behavior.
6. **Report:** one short summary with accepted changes, rejected changes (with reason),
   issue drafts and unmeasured claims.

## 4. Safety rules

- The loop never edits the harness core and never opens a PR.
- Secret/PII redaction runs before any issue body is shown or sent.
- Every wait/retry is bounded; failures end in a terminal state with a reason.
- All proposals link to the evidence that motivated them; no change from a single
  unverified failure without a stated rule.
- Derived state lives in `.storage/`; committed docs stay inside `docs/`.

## 5. Acceptance Criteria

- **AC-1:** Evidence is collected from existing artifacts; derived state only in
  `.storage/`.
- **AC-2:** Each finding is classified with cited evidence; unclear findings are reported
  only.
- **AC-3:** Project changes are approved proposals tested in shadow/A-B before enable,
  with rollback; metric regressions reject the proposal.
- **AC-4:** Core defects produce a deduped, redacted GitHub issue draft; creation is
  opt-in and only after approval; never a code edit or PR.
- **AC-5:** Runs are `--once` or scheduled, never a daemon; no stray `.md` files.
- **AC-6:** Every change or issue links to evidence and run IDs; measured effect is stated
  or marked unmeasured.
