---
type: Spec
id: SPEC-H59
title: Adaptive Project Harness — Setup, Profiles and Metrics
description: "A conversational setup produces a confirmed project harness (config, guardrails, skills, tools, profile). Profiles frontier/middle/local select harness behavior by model capability; metrics compare model x profile x task type before promoting a profile."
rag_index: false
tags: [spec, adaptive-harness, profiles, setup, metrics]
related:
  - docs/architecture/ARQ-H03-adaptive-harness-intent.md
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/specs/SPEC-H38-feature-toggles-shadow-mode.md
  - docs/specs/SPEC-H37-feature-catalog-and-usage-signal.md
  - docs/specs/SPEC-H44-project-bootstrap-and-project-scope.md
  - docs/specs/SPEC-H36-project-skill-calibration-and-mcp.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-16T00:00:00Z
horizon: V2
adrs: [ADR-H07]
status: active
delivery: implemented-unverified
acs:
  AC-1: "Setup asks the user for intent, stack, verification commands, protected/read-only areas, secrets policy, model capability tier and desired autonomy; it writes nothing before showing a plan and getting confirmation."
  AC-2: "Generated project harness records profile, model tier, intent, non-goals and references in versioned repo files; invalid config fails closed under the existing harness config validation."
  AC-3: "Profiles frontier, middle and local define tools, scaffolding, context policy, guardrails, autonomy and thresholds; safety guardrails stay enabled for every profile and an unknown model falls back to a conservative profile."
  AC-4: "Metrics are reported per model x profile x task type from existing receipts/events and A/B runner data: success rate, tokens per solved task, cost, cache hit, turns, verify PASS rate, hook denial precision, retries, bypass/escape and post-merge regressions."
  AC-5: "A profile is promoted for a model/task class only after a measured comparison shows no success regression and a stated token/cost result; otherwise it remains experimental."
  AC-6: "Agents can read the setup output directly: a short intent file, the profile name and the config paths are named in one place linked from the project's AGENTS.md."
  AC-7: "The generated harness is artisanal per repo: hkit is the shared substrate, and the setup may compose project-specific conventions/rules, skills, hooks/guardrails, verify commands/path rules, profiles, packs/verifiers and host shims; it never freezes one preset, never modifies the core, and never weakens safety invariants (Bronze read-only, secret redaction, fail-closed verification, receipts, no bypass)."
---

# SPEC-H59 — Adaptive Project Harness: Setup, Profiles and Metrics

> **Status:** Draft for review. No implementation yet.

## 1. Context

Installing `hkit` must not freeze one fixed harness preset. `hkit` is the portable,
deterministic substrate (checks, receipts, hook engine, path rules, packs, skills,
feature toggles, verification); each repo composes its **own artisanal harness** on top:
conventions/rules, project skills, hooks/guardrails, custom verify commands/layers,
profiles, packs/verifiers and thin host shims. The owner/agent can add, remove and tune
these as the project learns, while the safety floor stays fixed. Evidence from the
2026-12-16 research (`docs/reports/2026-12-16-harness-and-adlc-research.md`) says:

- one preset does not fit every repo, model or risk profile; harnesses are shaped by
  the project's codebase, conventions and feedback loops;

- a minimal harness saves cost with frontier models, while weaker models are more
  sensitive to harness quality and often need more scaffolding;
- harness primitives encode model assumptions and become overhead when the model changes;
- prose instructions are weaker than checks enforced in code;
- the existing `hkit` has config (`harness.yaml`), packs, feature toggles/shadow mode
  (SPEC-H38), usage signal (SPEC-H37), project skills (SPEC-H36) and the `feature_ab`
  runner, but no named profile selected by model capability.

## 2. Scope

In scope:
- A conversational setup flow that interviews the user and writes a confirmed project
  harness (config, guardrails/hooks selection, skills, enabled hkit tools, profile).
- Named profiles `frontier`, `middle` and `local` with explicit field sets.
- A metrics definition per model x profile x task type and a promotion rule.

Non-goals:
- Changing the harness core into a non-deterministic or model-driven engine.
- Automatically detecting or writing config without user confirmation (SPEC-H44 withdrew
  the previous automatic bootstrap for that reason).
- Training models or LoRAs (deferred to SPEC-H60's later phase).
- Moving repository directories (ADR-H07 is accepted; existing harness paths stay
  unchanged and physical creation of `projects/` waits for validation of the design set).

## 3. Setup flow

Questions to the user, in order:
1. Intent: what should agents do in this repo, and what must they not do?
2. Stack and commands: languages/frameworks, build, test, lint, format, verify.
3. Risk: protected/read-only paths, secret locations, areas needing human approval.
4. Model capability: `frontier`, `middle` or `local` (per task class if needed).
5. Autonomy: checks before merge, review level, merge level.
6. References: links or docs the project must follow.

Output before writing: a plan with the chosen profile, files to create/change, guardrails,
skills, rules/conventions, hooks and tools. The user confirms. Only then the files are
written and validated. A failed validation exits fail-closed and leaves no partial
config. The plan explicitly says what is **project-specific craft** (added/removed for
this repo) versus the **fixed safety floor**.

Stack guidance comes from `docs/best-practices/<stack>.md` (Rust, Python, TypeScript, Elixir);
all stacks follow vertical slices (ADR-H09).
Those pages are guidance for setup, skills and hints; deterministic checks stay in the
packs and `hkit verify`.

Proposed artifacts (names to be fixed in implementation):
- project config entries for profile, tier, intent and references;
- project conventions/rules (short, enforced where possible; guidance that can be
  checked belongs in a check/pack or `verify` rule, not prose);
- `.hkit/` or project skill files for project-specific skills (`.hkit/skills/<slug>/`);
- project hooks/guardrails: thin host shims and hook policy/config that call
  deterministic hkit checks or project verify commands (no gate policy in the shim);
- project verify commands/path rules, optional custom layer verifiers/packs and feature
  toggles (shadow before deny where practical);
- one short intent document linked from the project's `AGENTS.md`.

The harness is deliberately artisanal: start minimal, add a rule/skill/hook only when it
answers a real failure or repo need (Subtraction-First), remove stale ones, and version
all project harness files in git so they are reviewable. The agent can propose/generate
them via setup or SPEC-H60 evolution, but accepted changes need the normal review/merge
gates and cannot bypass core safety invariants.

## 3.1 Fixed floor vs project craft

| Always on (core safety floor) | Project-specific craft (composable per repo) |
|---|---|
| Bronze/read-only sources, secret/PII redaction, loop/write guards, fail-closed verification, receipts bound to hashes, no bypass of required checks | Conventions/rules, skills, profiles, hook/guardrail selection, verify commands and path rules, custom checks/packs/verifiers, context/hint policy, autonomy thresholds, host shim config |

## 4. Profiles

Each profile is a named configuration. Safety guardrails (Bronze/read-only, secret
redaction, loop guard, fail-closed verification) are always on. Only scaffolding,
tool set, context policy, autonomy and thresholds vary.

| Field | frontier | middle | local |
|---|---|---|---|
| Scaffolding / prompt | minimal, task + constraints | medium, workflow hints | guided, short steps |
| Tools enabled | shell + core verify/intel | shell + more hkit tools | structured tools and hints |
| Context policy | model-managed, on-demand hints | budgeted hints | smaller budget, earlier hints |
| Guardrails | always-on safety | always-on safety | always-on safety + stricter limits |
| Autonomy | up to highest earned level | gates on spec/PR | gates on spec/PR/merge |
| Fallback | n.a. | default for known middle | default for unknown and low-capacity |

## 5. Metrics and promotion

Measure per model x profile x task class:
- success rate (task pass);
- tokens per solved task, cost, cache hit;
- turns and tool calls;
- verify PASS rate and hook-denial precision;
- retries, bypass/escape attempts, post-merge regressions (revert or follow-up fix).

Sources: existing receipts and events (`features_profile`, token accounting),
`harness/feature_ab` runner, shadow-mode runs and judge verdicts. No new telemetry
service is required for the first slice.

Promotion rule: a profile becomes the default for a model/task class only when a measured
comparison (A/B or paired runs) shows no success regression and a stated token or cost
result. Otherwise it stays `experimental`.

## 6. Acceptance Criteria

- **AC-1:** Setup asks intent, stack, commands, risk, model tier and autonomy; writes
  nothing before plan confirmation.
- **AC-2:** Written harness records profile, tier, intent, non-goals and references;
  invalid config fails closed.
- **AC-3:** `frontier`, `middle`, `local` fields exist; safety guardrails are always on;
  unknown model falls back conservatively.
- **AC-4:** Metrics per model x profile x task type are computed from existing
  receipts/events and A/B runner data.
- **AC-5:** Promotion requires measured comparison with no success regression.
- **AC-6:** Agents find intent, profile and config paths from one place linked in the
  project's `AGENTS.md`.
- **AC-7:** The harness is artisanal per repo: setup composes project-specific
  conventions/rules, skills, hooks/guardrails, checks, profiles and shims on top of
  hkit; no frozen preset; no core modification; safety floor and fail-closed invariants
  stay enforced; unused/stale craft can be removed.
