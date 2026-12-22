---
type: Spec
id: SPEC-H28
title: RED Commit Task Lookup Across Specs (and end-gate reason separator)
description: "The `test(Tnn): RED` receipt-gate exception reads only the first `docs/tasks/*/Tnn.md` in sorted order, so it never matches a newer spec's task, and it blocked all four SPEC-H26 workers. The lookup now checks every candidate and accepts a spec-scoped subject. The end-gate FAIL reason also gets a separator before the failure lines."
rag_index: false
tags: [spec, contract, red-commit, receipts, end-gate]
related:
  - crates/hkit-core/src/contract.rs
  - crates/hkit-cli/src/contract.rs
  - crates/hkit-cli/src/end_gate.rs
created: 2026-11-27T21:00:00Z
updated: 2026-11-27T21:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`hkit_core::contract::red_subject_task` returns `Tnn` for `test(Tnn): RED`, as today. For `test(<SPEC> Tnn): RED` it returns `<SPEC>/Tnn`, where `<SPEC>` starts with `SPEC-`, is followed by at least one character, all of them ASCII alphanumerics or `-`, and is separated from `Tnn` by exactly one space. Every other shape returns `None`, including today's rejected ones, a trailing suffix such as `RED extra`, a `/` or `..` in `<SPEC>`, a bare `SPEC-`, and two spaces."
  AC-2: "`red_commit_allowed(subject, staged, task_texts_for: impl Fn(&str) -> Vec<String>)` is true only when `staged` is non-empty and **at least one** returned task text has a non-empty `tests_frozen` that contains every staged path. An empty result, or texts without frontmatter or without `tests_frozen`, gives false."
  AC-3: "The CLI lookup (`crates/hkit-cli/src/contract.rs`, replacing `task_text_for`) returns, for `<SPEC>/Tnn`, the text of `docs/tasks/<SPEC>/Tnn.md` if that file exists, and nothing else. For a bare `Tnn` it returns the text of every `docs/tasks/*/Tnn.md`, in sorted directory order. Example: with `docs/tasks/SPEC-A/T01.md` freezing `a_tests.rs` and `docs/tasks/SPEC-B/T01.md` freezing `b_tests.rs`, staging only `b_tests.rs` allows `test(T01): RED` and `test(SPEC-B T01): RED`, and denies `test(SPEC-A T01): RED`."
  AC-4: "On an auto-verify FAIL, the `end_gate.rs` deny reason is `<receipt reason ending in '.'> <failure lines joined by '; '>`, with exactly one space after the period, capped at 800 chars. Example: `... failed=1. FAILED tests/test_x.py::test_y - boom`. With no failure lines, the reason ends at the period, with no trailing space."
  AC-5: "`red_proof` (`crates/hkit-cli/src/contract.rs:280-340`) accepts both RED subject forms for its task. Given the frontmatter `spec` S and `task` T, the RED commit is the first log subject whose `red_subject_task` is `T` or `S/T`. A later subject closes the task window only when its `red_subject_task` is neither `T` nor `S/T`. A task whose RED commit is `test(SPEC-X T01): RED` passes `hkit verify --layer contract --task <brief>` exactly as one using `test(T01): RED` does."
---

# SPEC-H28 — RED Commit Task Lookup Across Specs

> **Baseline:** `spec-h26` @ `3a00867` (stacked on PR #24; `end_gate.rs` exists only there). **Horizon:** V2. **Source:** the SPEC-H26 execution (§6 "RED commits blocked") and the round-4 report §7 (P1, P3). **Review (Gemini):** r1 `ctx_c6200002cc71` FAIL, 0 P0, 1 P1, 3 P2 (`.storage/handoff/spec-h28-review-r1.md`).
  - P1: `red_proof` only knew `test(Tnn): RED`; it is now AC-5.
  - P2: the `red_fixture` line, a bare `SPEC-`, no trailing space when there are no failure lines, and the cross-spec note plus the lint note.
  All are applied, with no r2 (memory `spec-review-loop-cap`).

## 0. Evidence

1. **All four SPEC-H26 workers had their RED commit denied with `HG-COMMIT-NO-RECEIPT`.** Each matching `Tnn.md` sits in an older spec directory:
   - T01 in `SPEC-H0x`;
   - T02 in `SPEC-H06/T02.md`;
   - T03 in `SPEC-H08/T03.md`;
   - T04 in `SPEC-H06/T04.md`.

   `crates/hkit-cli/src/contract.rs:397-407` `task_text_for` sorts `docs/tasks/*` and returns the first `Tnn.md` it finds, whose `tests_frozen` lists other files. The coordinator had to answer each worker's question (option a: skip RED, single `feat` commit). That cost 4 ask/reply round trips and lost the RED-commit evidence in git history.
2. **The spec-scoped subject that the coordinator briefs used does not parse.** The briefs said `test(SPEC-H26 T0n): RED ...`, but `red_subject_task` (`crates/hkit-core/src/contract.rs:191-201`) accepts only `test(Tnn): RED`, exactly.
3. **The FAIL reason runs the summary and the failure lines together.** A live probe gave `failed=1.FAILED tests/test_x.py::test_y - boom` (`end_gate.rs:185-188` pushes `.` and then the lines with no space).

## 2. Target Behavior

### 2.1 Core (AC-1, AC-2, T01: `crates/hkit-core/src/contract.rs`, `contract_tests.rs`)
- `red_subject_task` (`:191-201`): strip `test(` and `): RED` as today.
  - If the inner text has one space, split it into `<SPEC>` and `Tnn`, validate both (AC-1), and return `format!("{spec}/{task}")`.
  - Otherwise, apply today's `Tnn` check.
- `red_commit_allowed` (`:237-257`): change the closure to `Fn(&str) -> Vec<String>` and allow when `.iter().any(..)` text passes today's frozen check (AC-2).
- `contract_tests.rs:406-424` and `:466-495`:
  - add rows for the new shapes (`test(SPEC-H26 T01): RED` → `SPEC-H26/T01`; `test(SPEC-H26  T01): RED`, `test(SPEC-../x T01): RED`, `test(H26 T01): RED` → `None`);
  - convert the closures to return `Vec`;
  - add a two-candidate case where only the second covers `staged`.
  - The new tests carry `// SPEC-H28:AC-1` and `// SPEC-H28:AC-2`.

### 2.2 CLI lookup (AC-3, T01: `crates/hkit-cli/src/contract.rs`, `contract_tests.rs`)
- Replace `task_text_for` (`:397-407`) with `task_texts_for(repo, key) -> Vec<String>`, as AC-3 says. `red_commit_gate` (`:433`) passes it.
- Add `contract_tests.rs` `// SPEC-H28:AC-3`, which builds the two-spec fixture on the pattern of `red_fixture` (`:178-196`). It checks the three subjects from AC-3 with `red_commit_gate`, plus `pre_receipt_gate` for `test(T01): RED` (`None`, so allowed).
- `red_proof` (AC-5):
  - `:292-293`: read `spec = get_str(&front, "spec")`, and find the RED commit by `red_subject_task(s)` equal to `task` or `format!("{spec}/{task}")`.
  - `:332`: apply the same two-form check.
  - `contract_tests.rs` `// SPEC-H28:AC-5`: the existing `red_proof` happy-path test, rerun with the subject `test(SPEC-T T01): RED`, must give no `HG-RED-UNPROVEN` finding.
- A bare `test(Tnn): RED` can stage a file that another spec's `Tnn.md` freezes. It still cannot stage a non-frozen file, and the spec-scoped form (§2.4) avoids the ambiguity. This is accepted as-is.
- `lib.rs:2` and `main.rs:2` deny `clippy::unwrap_used`, `expect_used` and `panic` in test files too, so the new assertions avoid `.unwrap()` and `.expect()`.

### 2.3 End-gate reason (AC-4, T02: `crates/hkit-cli/src/end_gate.rs`, `end_gate_tests.rs`)
- `end_gate.rs:185-188`: after the period, if `failure_lines(repo)` is non-empty, push one space and then `lines.join("; ")`.
- `end_gate_tests.rs`: the existing FAIL test also asserts `reason.contains("failed=1. FAILED tests/test_x.py::test_y")` (`// SPEC-H28:AC-4`).

### 2.4 Template (T03, coordinator: `templates/worker_brief.md`)
- Add one line to the brief template saying RED commits use exactly `test(<SPEC-ID> T<nn>): RED` and stage only `tests_frozen` paths.

## 3. Leaf Tasks

| ID | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/contract.rs`, `crates/hkit-core/src/contract_tests.rs`, `crates/hkit-cli/src/contract.rs`, `crates/hkit-cli/src/contract_tests.rs` | AC-1, AC-2, AC-3, AC-5 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test` |
| **T02** | `crates/hkit-cli/src/end_gate.rs`, `crates/hkit-cli/src/end_gate_tests.rs` | AC-4 | — | same as T01 |
| **T03** | Coordinator: `templates/worker_brief.md`, this spec (log), `docs/INDEX.md`, `mise run install`, verification | — | T01, T02 | `mise run test-all`, `mise run ci-gate`, `hkit doctor --repo .`, `hkit verify --layer contract` |

T01 and T02 touch disjoint files and run in parallel. **T01 dogfoods its own fix:** its worker cannot RED-commit until the fix lands, so it follows the SPEC-H26 option (a), one `feat` commit. T03 then proves AC-3 live, by RED-committing a frozen test with `test(SPEC-H28 T01): RED` in a throwaway branch.

## 4. Non-Goals
- No change to what a RED commit may stage (only `tests_frozen` paths), to `classify_red`, or to the `HG-COMMIT` receipt rule.
- No renaming of existing task files or directories.
- No change to the data-ml TUI probe flake (`test_tui_probe_env_layers_over_term`), which stays a separate investigation.

## 5. Verification (T03)
1. Merge T01 and T02, run `mise run install`, then the T03 checks.
2. Live: in a scratch git repo laid out with `docs/tasks/SPEC-A/T01.md` and `docs/tasks/SPEC-B/T01.md`, check with the installed `hkit hook pre --cmd 'git commit -m "test(SPEC-B T01): RED"'`:
   - it is allowed with only the frozen file staged;
   - it is denied with a non-frozen file staged.
3. Live: reuse the SPEC-H26 `probe_c2.sh` failing case. The reason now reads `failed=1. FAILED ...`.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T02 (parallel child worktrees `h28-t01`, `h28-t02`) | `opencode/hy4-flash-free` (the `cent-ai/deepseek-v4.1-flash-free` daily pool was still used up) |
| 2 | T03 (coordinator) | — |

Execution:

- **T01** (`ctx_79dd843e0a93`, `73576d4`). RED, run without a RED commit as the brief said, because this bug blocks one:
  - core `left: None, right: Some("SPEC-H26/T01")`;
  - CLI `red_commit_gate(... 'test(T01): RED')` false, and `HG-RED-UNPROVEN: no RED commit` for the spec-scoped subject;
  - `E0271` for the `Vec` closure.

  `cargo test` passed 253+4+3+184. Line counts: core `contract.rs` 583, core `contract_tests.rs` 522, CLI `contract.rs` 452, CLI `contract_tests.rs` 645. AC-5 adds a spec-scoped test next to the bare-form happy path and does not replace it.
- **T02** (`ctx_d5ed168e5d3f`, `9eb8c6e`). RED: the reason was `failed=1.FAILED tests/...`. `cargo test` passed 443. A new case asserts that with no failure lines the reason ends at the period.
- **T03:**
  - Both merged into `spec-h28` without conflicts (`c8bbadb`). `mise run install` gave `hkit 0.1.0 (c8bbadbe725e)`, `install.stale: false`.
  - `mise run test-all` exited 0: cargo 254+4+3+184, harness 67, data-ml 365, adapters 38. `mise run ci-gate`, `hkit doctor` and `hkit verify --layer contract` passed. `pgrep 'opencode.real serve --service'` stayed empty.
  - `templates/worker_brief.md` now names the RED subject.
  - Live probe with the installed hkit, on a scratch repo where `SPEC-A/T01` freezes `src/a_tests.rs` and `SPEC-B/T01` freezes `src/b_tests.rs`, with only `src/b_tests.rs` staged:

    | subject | result |
    |---|---|
    | `test(T01): RED` | exit 0 (allowed) |
    | `test(SPEC-B T01): RED` | exit 0 (allowed) |
    | `test(SPEC-A T01): RED` | exit 2 `HG-COMMIT-NO-RECEIPT` |
    | `test(SPEC-B T01): RED` with non-frozen `src/lib.rs` also staged | exit 2 `HG-COMMIT-NO-RECEIPT` |

  - The `probe_c2.sh` failing case now reads `failed=1. FAILED tests/test_x.py::test_y - boom`.
