---
type: Report
title: "Lauren Tan Reference — All Code Is Slop (Except Mine)"
date: 2026-12-16
status: reference
rag_index: false
tags: [reference, lauren-tan, adlc, sdlc, verification, trust, software-factory]
related:
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/architecture/ARQ-H03-adaptive-harness-intent.md
  - docs/reports/2026-12-16-formal-verification-and-ai-testing.md
  - docs/reports/2026-12-16-harness-and-adlc-research.md
---

# Lauren Tan Reference — All Code Is Slop (Except Mine)

Source: Lauren Tan (poteto), SpaceXSI — *All Code Is Slop (Except Mine)*, AI Engineer
Code Summit 2026.
- Talk: <https://ai.engineer/talks/O_zcc6Xl12g-all-code-is-slop-except-mine>
- Video: <https://www.youtube.com/watch?v=O_zcc6Xl12g>
- Reading edition: <https://ai.engineer/code/2026/talks/lauren-tan>
- Public talk data checked on 2026-12-16 contains one AI Engineer talk with her as
  speaker.

This is a primary reference for our ADLC/SDLC intent. It matches the "trust by
investing in the agent environment" position and gives a concrete order of investment.

## 1. Core thesis

- Agents make everyone a "coding machine"; the engineer's job is to keep or improve
  quality while shipping much faster.
- Trust is not blind. It comes from investing in the agent's environment so the agent
  can check its own work and revise it.
- **Do not automate a bad loop.** First make the inner loop write good code and verify
  it; only then add an automated trigger to scale.
- Results claimed: 3,127 PRs shipped by one engineer in one month; 10,926 team PRs in
  October with ~227 contributors; about one stable client release per day; revert rate
  around 0.5% (this metric does not count bugs fixed by a later PR); startup, typing and
  chat navigation faster than launch.

## 2. The Poteto pyramid (inverse trust pyramid)

Widest and cheapest-to-maintain at the top; narrowest and most expensive at the tip:

1. **Codebase** — API design, architecture, refactoring. Remove the choice that causes
   mistakes.
2. **Static analysis** — lint rules, types, compilers, tests, CI. Catch choices the code
   still allows.
3. **Verification** — formal (TLA+, Lean, property-based tests) and runtime (running app,
   feature map, screenshots/video, debugger).
4. **Prose** — rules, skills, `AGENTS.md`. For decisions that still need judgment.
5. **Human review** — most expensive; keep it for what cannot be moved upward.

Rules from the talk:
- Whenever you correct an agent, add a lint rule or change the API so the mistake cannot
  recur. The team tracked this counter from 7 to 167 rules.
- **Code is memory.** Old workarounds and comments teach the next agent what is normal.
  Clean up deprecated patterns after adding a guard.
- Guidance belongs in lint diagnostics, where the agent sees it at the moment of
  violation; a stale comment or a warning in Markdown does not stop the change.
- The team banned ~99% of comments and stopped unsolicited Markdown generation.
- Directory names and boundaries are context: explicit `main`/`renderer` folders plus a
  dependency analyzer and lint rules prevent forbidden imports.

## 3. Runtime and formal verification

- Runtime evidence: the agent runs the app, uses reusable CLI drivers from skills, and
  records a screenshot or video of the result; debugging tools such as the Chrome
  DevTools Protocol are available to the agent.
- **Feature map**: a user-perspective map of features and paths, plus a shared CLI to
  exercise them; saves tokens and gives the team a testable driver.
- A **statechart skill** (`pstack`) visualizes the user-facing state machine so reviewers
  compare expected transitions with screenshots/video.
- Formal techniques are complementary: TLA+ for multi-device notification flow, Lean for
  an algorithm behind a virtualization library, property-based UI tests with Bombadil.
  Early results caught real bugs; they do not replace running the app.
- Verification consumes most tokens: one cited experience is ~70% on verifying patches
  and 20–30% on creating them. Checks became practical because agents help write and
  maintain them.

## 4. Loops and factory

- **Inner loop:** agent writes good code, verifies it, finds issues and revises.
- **Outer loop (shared team bot):** triggers such as Linear tickets, Slack messages,
  feedback on X, cron schedules, or Datadog/Sentry alerts start a task.
- **Factory:** an automated trigger once the inner loop is reliable. Their release
  trigger starts a project that runs the build, fuzzes it as a user would, opens a PR
  with a fix and auto-merges. Automerge works because the path is constrained (framework,
  lints, verification tools) before automation is added.

## 5. Alignment with our ADLC/SDLC

| Lauren Tan point | What it asks of our SPEC-H61 / SPEC-H60 |
|---|---|
| Inverse trust pyramid | Prefer codebase and static checks over prose and human review. Our generated rules/skills stay the smallest layer; each recurring correction should become an API change, lint/type/test or verify check where possible. |
| Code is memory | Evolution loop (SPEC-H60) must also propose removing deprecated patterns/warnings and old examples, not only adding new guardrails. |
| Feature map + runtime verification | ADLC record/loop should include user-facing feature map, reusable CLI drivers and visual evidence for UI/behavior changes (supports our runtime/visual evidence work). |
| Formal verification tier | Matches our verification ladder; TLA+/Lean/property tests are optional layers above static checks, not the first gate. |
| Do not automate a bad loop | Autonomy L3/L4 and automatic triggers require a measured working inner loop; promotion is evidence-based. |
| Revert rate alone is incomplete | Measure reverts plus follow-up fixes and user-visible outcomes (startup, typing, navigation), not PR volume alone. |
| Verification tokens | Budget assumes verification is a large share of tokens; track tokens per verified change, not only cost per PR. |
| Guidance at violation time | Prefer lint diagnostics/explicit error messages over long prose instructions; keep `AGENTS.md` small. |

## 6. Notes for our reference set

- Add her talk as a primary ADLC/SDLC reference, alongside the software factory and
  quality-gate talks already in `2026-12-16-harness-and-adlc-research.md`.
- Do not copy the "ban comments" rule as-is: her context is an agent-heavy codebase
  with lint diagnostics. Our repo relies on comments that explain invariants and
  sources; the transferable rule is "when a repeated correction can be enforced by code
  or an API, do not leave it as prose".
- Her results are company-reported (no independent audit in the talk); treat numbers as
  reference claims, not as benchmarks we proved.
