---
type: Spec
id: SPEC-H08
title: Hooks Gate Deliverables, Not Thinking
description: Hooks must never block analysis, research, artifact writing or their own recovery; they gate commits and done reports. Also closes the SPEC-H07 dogfood gaps on ATR range and test-name citations, ratchet rebase on scope change, and test-file exclusion.
rag_index: false
tags: [spec, hooks, stop-gate, commit-gate, bronze, headless, config, contract, atr, ratchet, dogfood]
related:
  - docs/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md
  - docs/specs/SPEC-H07-product-repo-portability-for-contracts.md
  - crates/hkit-cli/src/hook.rs
  - crates/hkit-cli/src/hook_state.rs
  - crates/hkit-cli/src/loop_guard_state.rs
  - crates/hkit-core/src/hooks.rs
updated: 2026-11-26T14:00:00Z
horizon: V1
adrs: [ADR-H04]
status: draft
surfaces: [cli]
acs:
  AC-1: "With an invalid or newer harness.yaml, read-only tools and the recovery commands (git read commands, cargo build/test/fmt/clippy, hkit doctor, hkit verify) are allowed; mutating tools are still denied with HG-CONFIG-INVALID."
  AC-2: "HG-HEADLESS-NO-QUESTION fires only in a dispatched worker session; an interactive Orca chat with a human can ask questions."
  AC-3: "Bronze protection under .claude/projects covers transcripts and subagent logs but not the agent memory directory (.claude/projects/*/memory/)."
  AC-4: "When every dirty path is documentation (*.md outside the stack source roots, templates/, docs/), the stop and done gates accept a docs receipt from the contract layer alone, without running the code stacks."
  AC-5: "A command `hkit verify ... && git commit ...` (verify first, joined by &&, no other segment) passes the commit pre-hook; the commit only runs if verify succeeds."
  AC-6: "Writes outside the repository (scratchpad, /tmp, Orca chat scratch) never dirty the tree and never trigger the stop, done or commit gates."
  AC-7: "Ranged gate citations count every gate in the range: `ATR-A01 through ATR-A07`, `ATR-A01..A07`, `ATR-A01..ATR-A07` and `ATR-T01-T04` expand to each ID with the same letters and digits in between."
  AC-8: "A test function named test_atr_a02_<anything> (any case) cites ATR-A02."
  AC-9: "The slop baseline records a scope hash; when scan_roots change, the ratchet re-ratifies instead of failing, and --update-ratchet writes the baseline even when the ratchet denies."
  AC-10: "With configured scan_roots, *.test.ts, *.test.tsx, *.spec.ts and *.spec.tsx files are excluded like Python tests."
  AC-11: "`hkit verify --ratchet --layer all` on a clean agent-harness tree passes: the root Python ruff format drift is fixed or excluded."
---

# SPEC-H08 — Hooks Gate Deliverables, Not Thinking

> **Baseline:** `EduardoShibukawa/spec-h07` @ `1073691` (PR #3). **Horizon:** V1. **Source:** blocks hit while building SPEC-H06/H07 and running the alti dogfood (2026-11-25/26).

## 1. Principle

A hook may stop an agent from **shipping** something unverified: a commit, a `worker_done`, a final stop with a dirty tree. It must not stop an agent from **thinking**: reading, searching, building, running tests, writing notes or research outside the repo, asking the human, or recovering from a broken config. Fail-closed applies at the delivery boundary, not at every tool call.

## 2. Problems (evidence from this session)

| # | Block | Where | Cause |
|---|---|---|---|
| P1 | A new `harness.yaml` key locked every shell command, even `git diff` and `cargo build`, until the binary was rebuilt (SPEC-H06 T03a). | `hkit-cli/src/hook.rs:593` | `evaluate_pre` denies any tool when the config does not parse. |
| P2 | The coordinator could not ask the human a question in an Orca chat. | `hkit-cli/src/loop_guard_state.rs:287` | "Headless" is `ORCA_AGENT_SESSION_ID` set, which every Orca agent session has. |
| P3 | Saving agent memory was blocked. | `hkit-core/src/lib.rs:48` | All of `.claude/projects` is Bronze, including `*/memory/`. |
| P4 | Writing or editing a spec ended the turn with HG-STOP-NO-RECEIPT / STALE-TREE until a full `hkit verify --diff` ran. | stop gate | A docs-only dirty tree needs the same receipt as a code change. |
| P5 | `hkit verify --diff && git commit ...` was denied with HG-COMMIT-STALE-TREE. | commit pre-hook | The hook judges the command before the verify inside it runs. |
| P6 | Workers could not finish on a clean tree. | `hkit verify` on a clean tree | Every stack runs, and 22 root Python files already fail `ruff format --check` on `main`. |
| D1 | alti cites gates as ranges; the contract counted 2 of 7 ATR-002 gates. | contract | Only literal tokens are read. |
| D2 | alti names tests `test_atr_a02_*`; that is already a citation. | contract | Not recognized. |
| D3 | Widening `scan_roots` failed the ratchet (suppressions 31 -> 38), and `--update-ratchet` would not write while it denied. | ratchet | Scope change is read as regression. |
| D4 | `*.test.ts` / `*.spec.ts` inside configured roots count as product code. | `is_slop_scan_path` | Only Python test patterns are excluded. |

## 3. Target Behavior

- **P1:** on HG-CONFIG-INVALID, `evaluate_pre` still denies mutating tools, but allows read-only tools (Read, Grep, Glob, ...) and shell commands whose first token is `git` with a read subcommand (`status`, `diff`, `log`, `show`, `rev-parse`, `ls-files`, `branch`), `cargo` (`build`, `test`, `fmt`, `clippy`, `run -p hkit-cli`), or `hkit` (`doctor`, `verify`). The hint names the rebuild path.
- **P2:** a worker session is identified by a dispatch marker that only Orca workers carry. T00 probes which marker is reliable (candidate: the worker dispatch env or the structured worker terminal); interactive chats never match.
- **P3:** Bronze under `.claude/projects` matches `*.jsonl` transcripts and `*/subagents/**`; `*/memory/**` is writable.
- **P4:** when every dirty path is a `.md` file outside the configured stack roots, the stop and done gates run the contract layer in-process and accept its receipt (`layers_checked: ["contract"]`). Any non-doc change keeps today's full receipt requirement.
- **P5:** the commit pre-hook allows exactly `hkit verify <args> && git commit <allowed commit args>` (one `&&`, no other operator); the `&&` makes the commit conditional on verify.
- **P6:** apply `ruff format` to the 22 drifting root files, and exclude `specs/*.md` and `docs/**/*.md` from ruff's markdown formatting so prose code blocks never fail the Python stack.
- **D1/D2:** citation parsing gains ranges (same letter prefix, numeric span, both endpoints inclusive, max span 50) and the `test_atr_<letters><digits>_` name form.
- **D3:** `SlopMetrics` gains `scope_hash` (blake3 of sorted scan roots + pack extensions); a different scope re-ratifies like a metrics-version migration. `--update-ratchet` writes even on Deny (explicit owner action).
- **D4:** configured-root exclusion adds `.test.ts`, `.test.tsx`, `.spec.ts`, `.spec.tsx`.

## 4. Leaf Tasks

| ID | Scope | ACs | Deps |
|---|---|---|---|
| **T00** | Probe (no code): find the env or process marker that distinguishes an Orca dispatched worker from an interactive Orca chat; record it in this spec | — | — |
| **T01** | `crates/hkit-cli/src/hook.rs` (+ its tests): config-invalid allowlist | AC-1 | — |
| **T02** | `crates/hkit-cli/src/loop_guard_state.rs` (+ tests): worker-only question block | AC-2 | T00 |
| **T03** | `crates/hkit-core/src/hooks.rs`, `crates/hkit-core/src/lib.rs` (+ tests): Bronze memory carve-out | AC-3 | — |
| **T04** | `crates/hkit-cli/src/hook_state.rs`, `crates/hkit-cli/src/hook_state_tests.rs`: docs-only receipt; verify-then-commit form; scratch-outside-repo regression test | AC-4, AC-5, AC-6 | T01 |
| **T05** | `crates/hkit-core/src/contract.rs`, `crates/hkit-core/src/contract_tests.rs`: range and test-name citations | AC-7, AC-8 | — |
| **T06** | `crates/hkit-core/src/lib.rs`, `crates/hkit-core/src/verify.rs`, `crates/hkit-cli/src/verify.rs`, `crates/hkit-cli/src/verify_tests.rs`: scope hash, update-ratchet on deny, TS test exclusion | AC-9, AC-10 | T03 |
| **T07** | root Python files flagged by ruff, `pyproject.toml` (ruff excludes) | AC-11 | — |
| **T08** | `docs/tasks/SPEC-H08/*`, `docs/INDEX.md`, this spec (`status: active`, log); rebuild and reinstall `hkit`; rerun the alti dogfood contract | — | all |

`hkit-core/src/contract_tests.rs` is at 744 lines: T05 must move the SPEC-H07 ATR tests into a new `contract_atr_tests.rs` before adding cases.

## 5. Non-Goals

- No relaxing of the commit, done or final-stop gates for code changes.
- No change to Bronze protection of transcripts.
- No UI snapshot producer or DESIGN.md work in alti (alti-side suggestions).

## 6. Design

No new CLI flags. Hint texts stay one line and name the next command.

```yaml probes
- argv: ["hkit", "verify", "--help"]
  expect: help
- argv: ["hkit", "doctor", "--repo", "/nonexistent"]
  expect: fail
```
