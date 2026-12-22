---
type: Spec
id: SPEC-H13
title: UI Layer Passes the Design Spec to the Visual Judge
description: "The UI layer of hkit verify gains `--ui-spec <path>`, forwarded as `--spec` to verify_ui, so a product repo's Design fields reach the visual judge."
rag_index: false
tags: [spec, verify, ui, design, judge]
related:
  - docs/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md
  - crates/hkit-cli/src/layers.rs
  - data-ml/src/hkit_data/verify_ui.py
updated: 2026-11-26T21:00:00Z
horizon: V1
adrs: [ADR-H04]
status: active
delivery: implemented-unverified
acs:
  AC-1: "`hkit verify --layer ui` accepts `--ui-spec <path>`; when the UI verifier runs (at least one of --ui-trace, --ui-snapshot, --ui-before, --ui-after), its argument list contains `--spec <path>` (resolved like the other path arguments), and without `--ui-spec` the argument list is unchanged."
---

# SPEC-H13 — UI Layer Passes the Design Spec to the Visual Judge

> **Baseline:** `main` @ `76045e6` (SPEC-H12 merged). **Horizon:** V1. **Source:** the alti dogfood (2026-11-26): alti's `mise run verify-ui-hkit` calls `hkit verify --layer ui ... --judge`, but `run_ui_verifier` (`crates/hkit-cli/src/layers.rs:308`) never passes `--spec`, so `verify_ui.py`'s `_extract_design` (SPEC-H06 3.5) always sees no spec and the judge never gets the product's design direction. **Review (Gemini, with alti SPEC-008):** r1 `ctx_688bc17b4390` WARN, 2 P2 (test through clap, cite the AC; report `.storage/handoff/spec-h13-alti008-review-r1.md`), applied.

## 1. Principle

SPEC-H06 3.5 made the visual judge compare against the spec's `## Design` fields (`identity`, `palette`, `typography`, `mood`, `dials`), and `verify_ui.py` already takes `--spec <path>`. The CLI layer is the only missing link; this spec adds it and nothing else.

## 2. Problem

`hkit verify --layer ui --ui-snapshot s.json --ui-before b.png --ui-after a.png --judge` runs `hkit_data.verify_ui` with `--snapshot`, `--before`, `--after`, `--judge`, and never `--spec`. There is no flag to pass one.

## 3. Target Behavior

- `LayerInputs` (`crates/hkit-cli/src/layers.rs`) gains `#[arg(long)] pub ui_spec: Option<PathBuf>`, next to the other `ui_*` fields.
- `run_ui_verifier` builds its argument list in a new private pure function `ui_verifier_args(opts: &LayerInputs, cwd: &Path) -> Option<Vec<String>>` (the current loop moved, not changed), which also calls `push_path_arg(&mut args, "--spec", p, cwd)` when `opts.ui_spec` is `Some(p)`. It still returns `None` when none of the four UI inputs is given, so `--ui-spec` alone never starts the UI layer.
- No change to `verify_ui.py`, the other layers, or the default behavior.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-cli/src/layers.rs` (field, `ui_verifier_args`), `crates/hkit-cli/src/layers_tests.rs` (new: one test, since the contract reads citations only from `*_tests.rs`, that starts with `// SPEC-H13:AC-1`, parses real argv through the clap parser that owns `LayerInputs`, and covers three cases: `--ui-spec` without a UI input gives `None`; a UI input without `--ui-spec` gives no `--spec`; a UI input with `--ui-spec` gives `--spec <resolved path>`) | AC-1 | — | `cargo test -p hkit-cli layers` |
| **T02** | Coordinator: `docs/tasks/SPEC-H13/*`, this spec (`status: active`, log), `docs/INDEX.md`; rebuild and reinstall `hkit`; run section 6 | — | T01 | `hkit verify --layer contract`, `mise run test-all` |

## 5. Non-Goals

- No new design parsing: the spec file must have a `## Design` section with `- **field**: value` lines (SPEC-H06 3.5).
- No alti change here; alti adds its `## Design` fields and passes `--ui-spec` in its own spec.

## 6. Verification (T02)

`hkit verify --help` lists `--ui-spec`. `hkit verify --layer ui --ui-snapshot <fixture> --ui-spec <spec with a Design section> --judge --offline --repo .` exits as it does without `--ui-spec`, and the unit test shows `--spec` in the argument list.

## 7. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01 | `opencode/hy4-flash-free` |
| 2 | T02 (coordinator) | — |

Spec review: one Gemini round shared with alti SPEC-008 (r1 `ctx_688bc17b4390`: WARN for this spec, 2 P2 applied before execution).

Issues found during execution:

- T01: the test builds a local clap parser that flattens `LayerInputs`, because the `Verify` subcommand's fields are private to `cli.rs`; it parses the same `#[arg]` definitions the CLI uses. `cargo test --workspace` 372 passed (was 371).
- Section 6: the reinstalled `hkit verify --help` lists `--ui-spec`; `hkit verify --layer ui --ui-snapshot <fixture> --judge --offline` exits 0 with and without `--ui-spec <spec with a Design section>` (both PASS).
- Coordinator spec mistake: T01 first put the AC-cited test in `layers.rs`'s inline `mod tests`, which the contract does not read (`is_test_path` needs `*_tests.rs`), so `HG-AC-UNCOVERED`; the worker moved it to `layers_tests.rs` in a second commit.
