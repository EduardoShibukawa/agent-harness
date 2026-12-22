---
type: Report
title: "Conversation Decisions and Open Questions (2026-12-16)"
date: 2026-12-16
status: reference
rag_index: false
tags: [decisions, open-questions, adlc, workshop, elixir, vertical-slices, references]
related:
  - docs/INDEX.md
  - docs/architecture/ARQ-H03-adaptive-harness-intent.md
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/specs/SPEC-H59-adaptive-project-harness.md
  - docs/specs/SPEC-H60-project-evolution-loop.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/reports/2026-12-16-elixir-and-llm-coding.md
  - docs/reports/2026-12-16-lauren-tan-reference.md
  - docs/reports/2026-12-16-open-questions-round2.md
---

# Conversation Decisions and Open Questions (2026-12-16)

This page is the readable summary of the design conversation. It links to the detailed
documents and lists what is decided, what is proposed and what still needs an owner
decision. Nothing here is implemented; no directories were moved and nothing was
committed.

## 1. Documents created during the conversation

- Research and references:
  - [External idea references](2026-12-16-external-idea-references.md)
  - [Harness (first) and orchestrator/ADLC research](2026-12-16-harness-and-adlc-research.md)
  - [Formal verification and AI testing](2026-12-16-formal-verification-and-ai-testing.md)
  - [Lauren Tan reference](2026-12-16-lauren-tan-reference.md)
  - [Elixir and LLM coding](2026-12-16-elixir-and-llm-coding.md)
  - [Open questions round 2](2026-12-16-open-questions-round2.md) (answers, research, first-slice tasks)
- Architecture and decisions:
  - [ARQ-H03 — Adaptive harness and multi-project intent](../architecture/ARQ-H03-adaptive-harness-intent.md)
  - [ADR-H07 — Multi-project layout and adaptive harness boundary](../adr/ADR-H07-multi-project-and-adaptive-harness.md) (Accepted)
  - [ADR-H08 — Elixir workshop runtime, state and code mode](../adr/ADR-H08-elixir-workshop-runtime.md) (Accepted)
  - [ADR-H09 — Vertical slice architecture and performance-only exception](../adr/ADR-H09-vertical-slice-architecture.md) (Accepted)
  - [SPEC-H59 — Adaptive project harness](../apps/hkit/specs/SPEC-H59-adaptive-project-harness.md)
  - [SPEC-H60 — Project evolution loop](../apps/hkit/specs/SPEC-H60-project-evolution-loop.md)
  - [SPEC-H61 — Orchestrator and ADLC boundary](../apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md)
  - [SPEC-H62 — Workshop runtime and code-mode tooling](../apps/workshop/specs/SPEC-H62-workshop-runtime-and-tooling.md)
- Best practices:
  - [Stack best practices README](../best-practices/README.md)
  - [Rust](../best-practices/rust.md), [Python](../best-practices/python.md),
    [TypeScript](../best-practices/typescript.md), [Elixir](../best-practices/elixir.md)

## 2. Decided in the conversation

1. **Harness first, then siblings.** Keep `hkit` Rust core/CLI deterministic and
   fail-closed. The orchestrator and ADLC are separate layers; dependency is one way
   (ADLC -> orchestrator -> harness).
2. **Elixir directly for the orchestrator.** No TypeScript/Python prototype for the
   orchestrator; existing Python/TS stay in `data-ml` and adapters. Rust harness is
   called through CLI/JSON (Port); NIF only for a small pure function, never for
   guardrails or verification (ADR-H08).
3. **Working name "oficina/workshop".** Avoid "software factory" as the product name.
4. **Workshop loop.** Owner creates intent/spec/tasks with the harness; agents plan,
   implement, verify and review; blocked/ambiguous/risky/repeated failures escalate to a
   human with a precise decision packet. Automate execution, not judgment. Do not
   automate a bad loop (Lauren Tan; SPEC-H61).
5. **Multiple agents, small roles.** Planner/spec critic, implementer, verifier,
   reviewer/integrator, retro/dream. Verifier/reviewer are independent from the
   implementer; start with few roles.
6. **Durable state and memory.** Append-only event log + derived state, starting with
   SQLite WAL (no custom database). Scope by intent, epic, task, run, decision, learning.
   Fresh bounded context per task; long sessions persist summaries/decisions, not raw
   chat. Receipts immutable; redact secrets/PII; runtime data stays out of git.
7. **Dream/evolution.** Reads the event log to propose guardrails, skills or core issue
   drafts with provenance (SPEC-H60); never edits the core or opens a PR by itself.
8. **Code mode instead of a free REPL.** Harness exposed as a versioned capability API;
   agent can call one function or run a small script against the same API in a sandbox.
   Read capabilities first, write/exec separate, every effect has a receipt, sandbox
   limits and no secrets; never eval untrusted code in the main BEAM. Keep code mode only
   where it measurably saves tokens (SPEC-H62).
9. **Human PR/review contract.** Every PR links intent/spec/task, acceptance criteria,
   evidence bound to commit hash, risk, rollback and one explicit review question; small
   diffs, bounded review queue. Humans review judgment, not mechanics; AI review avoids
   pedantic noise.
10. **Vertical slice architecture for all code.** Organize by use case/feature in all
    stacks, including future Elixir/ADLC. Deviations from best practices or slices need
    a written reason and are accepted only for a performance requirement that matters;
    mark unmeasured claims and remove exceptions when they stop paying (ADR-H09).
11. **Readable code for humans.** Human comprehension is the bar; comments explain why,
    invariants or sources. Fewer comments never means less readable code. Repeated
    corrections become API/lint/type/test checks or are cleaned up ("code is memory").
12. **Best practices and verification.** Stack guidance for Rust, Python, TypeScript and
    Elixir; classic gates remain fmt/lint/types/tests/verify. Formal verification,
    runtime evidence and AI evals are layers, not the first mandatory gate. Lauren Tan's
    inverse trust pyramid is a primary reference.

## 3. Open questions (need owner decision)

> **Update 2026-12-16 (round 2):** the owner answered Q1–Q7 and Q9–Q12; research,
> recommendations, the first-slice tasks and the remaining questions (Q8, Q13–Q15) are
> in [Open Questions Round 2](2026-12-16-open-questions-round2.md). Resolved: ADLC means
> agentic development lifecycle; create `projects/` when specs/tasks are defined; one
> OTP service; SQLite confirmed; sandbox and Elixir baseline researched; one Mix app
> with vertical slices; escalation defaults tunable; Elixir slice is the first slice;
> dream runs in the Elixir orchestrator with harness evidence.

1. **ADLC meaning/name:** "agent development lifecycle" or "agentic development
   lifecycle"? Working name "oficina" or another term; keep path `projects/orchestrator/`
   or rename to `projects/workshop/`?
2. **Physical layout timing:** approve ADR-H07 and create `projects/orchestrator/` and
   `projects/adlc/` now, or start the first Elixir slice in a branch/folder before moving
   anything? (No physical move happened yet.)
3. **Service shape:** one long-running Elixir/OTP service, or scripts/nodes plus an Orca
   bot and Orca automation triggers? How does the daily bot/automation plug in?
4. **State details:** SQLite file path (`.storage/orchestrator/`?), event tables vs
   JSONL + SQLite, retention/backup, and exactly where redaction happens. Is single node
   enough for the first year?
5. **Sandbox for code mode:** separate OS process, separate BEAM node, `sandbox-exec`
   (reuse the hkit macOS Bronze jail), or container? What is allowed for read vs
   write/exec; how are secrets injected (proxy vs ephemeral token); how is network
   denied? Which slice exposes the first mutating capability?
6. **Elixir app shape under vertical slices:** single Mix application with feature
   contexts vs umbrella. How to keep shared contracts without layer folders?
7. **Escalation policy:** attempt/token/time caps per risk class; what always escalates;
   who holds the queue; max review queue size; mapping to autonomy L1–L4.
8. **Code-mode API surface:** exact capability names/signatures, versioning, how docs are
   given to the model, structured error format, whether Elixir functions or a restricted
   DSL is evaluated, and how code-mode token savings are measured.
9. **Model/eval for Elixir:** which models/providers to test, which task set (own
   Gauntlet-like set or Gauntlet), pass@1/pass@repair/tokens metrics, how often to run,
   and whether to use ElixirLS MCP/Tidewave-style tools by default per profile.
10. **Elixir/OTP baseline:** Elixir 1.20 + OTP 28? Dialyzer optional or required in CI?
11. **First slice:** Elixir workshop spike (SPEC-H62 §8) first, or harness profiles +
    receipts (SPEC-H59), or ADLC record model? Proposed: agree contracts and run the
    Elixir slice first.
12. **Vertical slice rollout:** retrofit existing modules now or only when touched?
    Proposed: only when touched; record local performance exceptions in PR notes and
    structural ones in ADRs.
13. **Daily Orca scout bot (AI Engineer talks):** still proposed, not created. Approve a
    bot + daily automation that reads new AI Engineer talks, filters by our themes
    (harness, ADLC, verification, memory, tooling) and reports a short digest with
    seen-slug state? Where should it report (chat/thread/channel)?
14. **Dream scheduling:** explicit `--once` only (current rule) or scheduled via Orca
    automation; cadence and token budget.
15. **Doc finalization:** should this design set become ADR/SPEC accepted after the open
    questions above are answered? Which items stay proposals?

## 4. Suggested next steps

1. Answer open questions 1, 2, 3, 5 and 11 first; they unblock ADR-H07/H08 and the first
   slice.
2. Write/approve ADR-H09 in CONVENTIONS/INDEX (done here) and decide the retrofit rule.
3. Build the Elixir vertical slice from SPEC-H62 §8 with the exit criteria; no
   auto-merge.
4. Run a small Elixir eval (Gauntlet-like) before trusting model capability claims.
5. If approved, create the Orca scout bot/automation separately.
