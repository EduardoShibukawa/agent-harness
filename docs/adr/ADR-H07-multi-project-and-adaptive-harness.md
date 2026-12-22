# ADR-H07: Multi-Project Repo Layout and Adaptive Harness Boundary

- **Status:** Accepted (owner decision, 2026-12-16)
- **Related:** [ARQ-H03](../architecture/ARQ-H03-adaptive-harness-intent.md),
  [SPEC-H59](../apps/hkit/specs/SPEC-H59-adaptive-project-harness.md),
  [SPEC-H60](../apps/hkit/specs/SPEC-H60-project-evolution-loop.md),
  [SPEC-H61](../apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md),
  [SPEC-H62](../apps/workshop/specs/SPEC-H62-workshop-runtime-and-tooling.md),
  [ADR-H08](ADR-H08-elixir-workshop-runtime.md),
  [ADR-H09](ADR-H09-vertical-slice-architecture.md),
  [Round 2 report](../reports/2026-12-16-open-questions-round2.md),
  [ADR-H06](ADR-H06-progressive-project-skills-mcp.md)

## Context

1. This repository started as one project: the `hkit` harness (`crates/hkit-core`,
   `crates/hkit-cli`, adapters, packs, skills, schemas, data-ml).
2. New work now spans three different concerns:
   - the **harness**: deterministic execution, hooks, guards, verification, receipts;
   - the **orchestrator/agents**: workers, judge, dispatch, autonomy, sandbox policy;
   - the **ADLC/SDLC process**: intent, specs, evidence, review rules, decision records,
     lifecycle decisions and learnings.
3. Mixing these concerns in one product makes the harness carry policy it should not own.
   The harness must stay deterministic and fail-closed; orchestration and process policy
   change more often and depend on the project and the model.
4. Current invariants in `AGENTS.md` and `CONVENTIONS.md`: strictly two Rust crates,
   files `<= 750` lines formatted, no stray `.md` outside `docs/`, `templates/` and
   `skills/*/SKILL.md`, and derived state only in `.storage/`.

## Decision

1. **Keep `hkit` at its current paths.** Do not move crates, adapters, packs, schemas,
   or docs. Moving would break local installs, hooks, `mise` tasks and history.
2. **Create sibling projects under `projects/` once the specs and tasks are defined:**
   `projects/orchestrator/` for the Elixir workshop runtime (ADR-H08) and
   `projects/adlc/` later. Specs are SPEC-H61/H62; the first-slice task list is in the
   [Round 2 report](../reports/2026-12-16-open-questions-round2.md). Each project gets its own
   `AGENTS.md`, README, tests and `mise` task. The root `AGENTS.md` stays the map plus
   shared invariants.
3. **Dependency direction is one way:** ADLC/SDLC uses agents/orchestrator; agents use
   the harness CLI/config; the harness never knows or imports agents or the process.
4. **Orchestrator language is Elixir** (ADR-H08); the ADLC project stays open. A new
   Rust crate requires a separate ADR that amends the two-crate invariant.
5. **Adaptive behavior lives in configuration and project craft, not the core.** The
   core keeps deterministic checks and opens/closes named features. `hkit` is the
   shared portable substrate, not a frozen harness: each repo composes an artisanal
   harness from config, project conventions/rules, skills, thin hooks/guardrails,
   verify rules/packs, profiles and host shims (SPEC-H59). The safety floor stays fixed;
   project craft can be added, tuned and removed as the project learns.
6. **No move of existing harness files.** Physical creation of `projects/orchestrator/`
   waits for validation of the design set; existing paths stay unchanged.

## Consequences

- The existing harness remains usable while the new layers are designed.
- Per-project configuration (`harness.yaml`, `.hkit/`) and per-project skills become the
  place for adaptivity.
- Each new project has clear ownership and its own language decision.

## Non-goals

- Moving existing directories or renaming the repo.
- Adding a third Rust crate.
- Letting a learning loop edit `crates/` or the harness core automatically.
