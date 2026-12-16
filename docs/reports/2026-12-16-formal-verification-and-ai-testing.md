---
type: Report
title: Formal Verification as Tests and Tests Needed for AI Systems
date: 2026-12-16
status: reference
rag_index: false
tags: [research, formal-verification, testing, ai-evals, security]
related:
  - docs/best-practices/README.md
  - docs/reports/2026-12-16-harness-and-adlc-research.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H59-adaptive-project-harness.md
---

# Formal Verification as Tests and Tests Needed for AI Systems

Research notes, not an adoption decision. Part 1 covers verification techniques that
strengthen deterministic code. Part 2 covers the test layers an AI/agent system needs
on top of classic unit and integration tests.

## Part 1 — Formal verification and stronger deterministic tests

### The practical spectrum

| Technique | What it gives | Cost | Where it fits in this repo |
|---|---|---|---|
| Property-based testing (`proptest`, QuickCheck) | Random inputs check invariants; shrinking gives a small counterexample | Low | Allowlist, Bronze path matcher, parsers, receipt invariants |
| Fuzzing (`cargo-fuzz`) | Coverage-guided search for crashes and panics on parsed input | Medium | Config/schema/hook-payload parsing |
| Deterministic Simulation Testing (DST) | Real state-machine code runs against fake clock/network/disk with random faults; every run is reproducible from a seed | Medium–High | Orchestrator retries, timeouts, lock/task ordering, multi-agent handoff |
| Bounded model checking (`Kani`) | Symbolic check of panics, overflow, assertions and some UB over bounded inputs; counterexample on failure | Medium | Pure Rust core functions with small inputs and clear safety properties |
| Interpreter UB checks (`Miri`) | Runs real tests under an interpreter that checks aliasing and UB rules | Low per test run | Any `unsafe`/FFI code (currently little or none) |
| Deductive verification (`Verus`, `Creusot`, `Prusti`) | Contracts (`requires`/`ensures`/invariants) proved for all inputs by an SMT solver | High (spec effort, partial Rust support) | Only small critical algorithms or lock/state invariants |
| Protocol modeling (`TLA+`, `Apalache`, `P`) | Exhaustive check of a high-level protocol/state machine, not the implementation | Medium–High | Orchestrator protocol and task state machine before coding |

Selected sources:
- [Kani](https://model-checking.github.io/kani/) — bounded model checker for Rust;
  [AWS: Verify the Safety of the Rust Standard Library](https://aws.amazon.com/blogs/opensource/verify-the-safety-of-the-rust-standard-library/).
- [Miri](https://github.com/rust-lang/miri) — UB checker for Rust.
- [Verus](https://github.com/verus-lang/verus), [Creusot](https://creusot.rs/),
  [Prusti](https://pm.inf.ethz.ch/research/prusti.html) — deductive verifiers for Rust.
- [FoundationDB Simulation and Testing](https://apple.github.io/foundationdb/testing.html)
  and [Deterministic Simulation Testing (Martin Fowler)](https://martinfowler.com/articles/deterministic-simulation-testing.html);
  [TigerBeetle VOPR](https://github.com/tigerbeetle/tigerbeetle/blob/main/docs/internals/vopr.md).
- [Proptest](https://github.com/proptest-rs/proptest) and
  [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz).

### Limits

- A proof only covers the stated property, assumptions and bounds. Kani is bounded unless
  loop contracts are used; Verus/Creusot cover a subset of Rust; TLA+ verifies the model,
  not the implementation.
- The main cost is writing the specification and keeping it true when behavior changes.
- Formal tools complement tests; they do not replace unit, integration or fuzz tests.

### Candidate use in `hkit` and the orchestrator

1. Start with **property tests** on pure guards: "no allowlisted command becomes denied
   without an explicit rule change", "Bronze writes never pass", "receipt hash covers the
   verified tree".
2. Add **DST** for the orchestrator/state machines: fake clock, injected failures,
   reproducible seeds; properties are safety (no double commit, no lost state) and
   bounded retries.
3. Add **Kani** for narrow Rust core invariants (no panic/overflow on boundary inputs) as
   an opt-in verification layer.
4. Use **TLA+/Apalache** only for the orchestrator protocol design before implementing
   complex concurrency.
5. Reserve **Verus/Creusot** for a small critical algorithm if a need appears.

## Part 2 — Tests needed for AI systems and agents

### Test layers

1. **Deterministic business logic:** classic unit/integration/contract tests. Anything
   not dependent on the model stays under existing `hkit verify`.
2. **Agent evals (offline):**
   - evaluate both the **trajectory/tool use** and the **final response**
     ([Google ADK evaluation](https://google.github.io/adk-docs/evaluate));
   - split **capability evals** (tasks the agent cannot do yet; low pass rate) from
     **regression evals** (tasks it already does; near 100% pass rate)
     ([Anthropic: Demystifying evals for AI agents](https://www.anthropic.com/engineering/demystifying-evals-for-ai-agents));
   - prefer code-based scorers over model judges where possible; calibrate model judges
     against human review; hold out a set to avoid overfitting to visible cases;
   - include cases from real failures, then keep them as regression cases.
3. **Adversarial and security tests:** OWASP's
   [AI Agent Security Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/AI_Agent_Security_Cheat_Sheet.html)
   lists a repeatable abuse-case matrix: prompt override, tool misuse, privilege
   escalation, memory poisoning, data exfiltration, recursive tool abuse, approval
   bypass and multi-agent chaining. Run these in CI when prompts, tools, policies or
   model providers change; add a regression case for every observed failure.
4. **Reliability tests:** mock external dependencies; inject tool/agent failures; verify
   timeouts, retry limits, cost/token limits and terminal states (see
   [Microsoft: Test and evaluate AI workloads](https://learn.microsoft.com/en-us/azure/well-architected/ai/test)).
5. **Online checks:** canary/shadow runs, production trace review, cost/latency and
   outcome metrics per model x profile x task type (SPEC-H59), promoted back into offline
   regression sets.

### Rules that keep evals honest

- Every eval states what pass/fail means and where the evidence comes from (receipt or
  trace), not a model's opinion alone.
- Do not let the agent rewrite the benchmark; eval definitions are reviewed like tests.
- Report measured results, sample size and the model/profile used; mark a claim
  unmeasured when no run exists.
- Prefer deterministic gates for anything a program can check; use model judges only
  for properties that need judgment.
- A flaky eval is a defect: fix the environment, seed, or task definition; do not delete
  it to get green.

### Suggested order for this repo

1. Keep the existing deterministic layer and add property tests + DST harness for the
   new orchestrator loop (SPEC-H61).
2. Add trajectory/outcome evals for agent runs with code-based checks first (verify pass,
   file scope, receipts, bounded cost); add calibrated judge scores second.
3. Add the OWASP abuse-case matrix as a security regression suite for hooks, skills and
   the `hkit-mcp` surface.
4. Evaluate Kani / TLA+ only on the narrow invariants from Part 1; do not make formal
   proof a merge gate until the property set is stable and CI time is measured.
