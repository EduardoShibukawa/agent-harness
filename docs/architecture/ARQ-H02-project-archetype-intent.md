---
type: Architecture
id: ARQ-H02
title: Foreign-Toolchain Repos — Intent (rev. 3)
description: hkit assumes one repo is one project with one of three toolchains. Revision 3 states only the intent that survives two FAIL verdicts - a repo-local pack for another toolchain must declare, run and count its tests through the existing verify path - and records every cut (archetype taxonomy, project identity, per-project storage, a parallel bootstrap command, and the doctor/detection extras of revision 2).
rag_index: false
tags: [architecture, intent, packs, toolchain, verify, monorepo]
related:
  - docs/specs/SPEC-H44-project-bootstrap-and-project-scope.md
  - docs/specs/SPEC-H07-product-repo-portability-for-contracts.md
  - CONVENTIONS.md
  - packs/typescript.json
  - crates/hkit-cli/src/verify.rs
updated: 2026-12-06T00:00:00Z
---

# ARQ-H02 — Foreign-Toolchain Repos: Intent (rev. 3)

> **Status:** Proposal, revision 3. Revision 1 failed on a dead `project:` abstraction, an archetype taxonomy that decided nothing and a parallel `bootstrap` command; revision 2 fixed those and then failed on five concrete defects in the remaining slice (an impossible AC, a split that broke `cargo test`, a manifest regression, a fail-open pack field and an orphaned `doctor` addition). This revision keeps the claim and deletes everything both judges rejected. The proposal that remains is [SPEC-H44](../apps/hkit/specs/SPEC-H44-project-bootstrap-and-project-scope.md) rev. 4: one atomic slice, no new command and no new module.

## 1. The claim

`hkit` behaves as if **one git repo is one project with one toolchain**, and that toolchain is one of `rust`, `python`, `typescript`. The per-path rule engine and the pack loader are already generic; the assumption survives in a handful of hardcoded names.

**Falsifiable form (the only one that counts):** take a Go service repo, add a repo-local `packs/go.json` and the four keys `hkit init` writes, and run `hkit verify` — the full command, not `--layer contract`. If it exits `0` with `tests_run > 0`, the claim "a repo outside the three stacks cannot go green" is false for Go, and by extension the closed assumption is not a real defect. If it exits `1` — for any reason except a genuine red test — the claim holds and the reason names the exact blocker to fix.

Revision 1's falsifier used `--layer contract`, which activates `stackless_layer` and runs no stack test at all (`crates/hkit-cli/src/verify.rs:525-526,646`). That was building to the test and is withdrawn.

## 2. Evidence in the current code

In scope (these are the blockers a foreign repo actually hits):

| # | What is fixed | Where | Consequence |
|---|---|---|---|
| E1 | `stacks` is a closed enum `[rust, python, typescript]` | `schemas/harness_config.schema.json:25-31`; mirror in `schemas/evidence_receipt.schema.json:33-37` | A Go repo cannot declare itself, and a receipt cannot record it. |
| E2 | Per-stack command overrides are three named fields | `VerifyCommandOverrides` in `crates/hkit-core/src/config.rs:22-44`; `schemas/harness_config.schema.json:33-53` | `verify_commands.go` is rejected by `deny_unknown_fields` even after the pack exists. |
| E3 | A `packs/` directory *replaces* the built-in packs | `load_active_packs`, `crates/hkit-cli/src/verify.rs:64-88` | Adding `packs/go.json` to a polyglot repo silently deletes rust/python/typescript packs. |
| E4 | Test counting recognises one output shape, and only TypeScript may report zero counters | `count_test_outcomes` + `stack == "typescript"`, `crates/hkit-cli/src/verify.rs:406-423,587-597` | `go test` prints `ok <pkg> <time>`, no `X passed`; `tests_run == 0` → `FAIL` on a green Go repo. |
| E5 | Diff filtering hardcodes the three extension sets | `filter_stacks_for_diff`, `crates/hkit-cli/src/verify_rules.rs:201-231` | `--diff` never selects a fourth stack. |
| E6 | A stack with no pack is skipped silently | `crates/hkit-cli/src/verify.rs:555-557`; `crates/hkit-cli/src/scoped_receipts.rs:97-101` | A typo in `stacks` verifies nothing and still passes. |

Known limits, deliberately **not** addressed here (rev. 1 tried, and they were cut with cause):

- **Identity is repo-wide.** `resolve_project_name` keys the library on `harness.yaml:project_name` or the repo directory (`data-ml/src/hkit_data/library.py:45`), so monorepo subprojects share one bucket. The fix requires a consumer and a storage contract that do not exist yet; the library has no `get(project)` and its `_slug` rejects `/` (`library.py:25`), and Medallion ingestion reads `receipts/*.json` non-recursively (`data-ml/src/hkit_data/connectors.py:586-588,625`).
- **Generation.** `run_init` writes `version`, `project_name`, `stacks`, `quota_threshold_pct` and stops (`crates/hkit-cli/src/config.rs:418-459`). Detecting stacks and rules is future work with no slice in SPEC-H44 rev. 4; if it ever lands it extends `init`, not a new subcommand.
- **The global layer is one set for every repo** (`crates/hkit-cli/src/skills.rs`). Unchanged.

## 3. What "correct" means for a foreign repo

Not an archetype taxonomy. A repo outside the three stacks is correct when, with no edits to Rust code:

1. it can declare its toolchain, and the declaration is checked against a pack that actually loads;
2. `hkit verify` runs that pack's commands and can tell a green run from a green run that executed nothing;
3. `--diff` selects the stack from the files that changed;
4. a declared stack with no pack fails closed instead of passing;
5. nothing above weakens this repo's own gate (its built-in packs keep loading).

That list is the whole intent. Any repo shape — service, library, workspace, pipeline — is served by the same five properties; rev. 1's five archetypes were labels over these, and four of them decided nothing.

## 4. Intent

- **I1 — One contract, validated against reality.** A stack name is accepted only if a pack for it is loaded. The check runs where packs are known, before any command executes.
- **I2 — No shadowing.** A repo-local pack adds a toolchain; it never removes a built-in one.
- **I3 — Green means tested.** A stack whose commands cannot report outcomes must declare how its output is counted, and that declaration lives in the pack, not in a stack-name branch.
- **I4 — Fail closed, at the documented exit code.** `verify` exits `1`, hooks exit `2` (`CONVENTIONS.md:22`). Rev. 1 asked for exit `2` on `verify`; that was wrong.
- **I5 — Subtraction holds.** No new crate, no new command, no new module, no new always-on hook work. Additions go into files and structures that already exist; `crates/hkit-cli/src/verify.rs` starts at 727/750 and is capped at 736 by SPEC-H44 AC-5, `crates/hkit-cli/src/hook.rs` (761 lines) is not touched, and no file crosses 750.

Promotion of anything to the global layer is an owner decision, not a measured threshold: there is no cross-repo telemetry to measure "used by ≥ 2 projects" (rev. 1's rule, withdrawn).

## 5. Success criteria (measured, in this order)

| ID | Criterion | Measurement |
|---|---|---|
| S1 | A foreign-stack repo verifies for real | Go fixture + repo-local pack, config = `hkit init` output plus `stacks: [go]`: `hkit verify` exit `0`, receipt `tests_run > 0`, no `--layer contract`, no `--force` |
| S2 | No shadowing, no silent skip | Same fixture keeps rust/python/typescript packs loadable; `stacks: [go]` with the pack removed exits `1` **before** running a command |
| S3 | No writes outside the repo | Content hash of `$HOME/.config`, `$HOME/.claude`, `$HOME/.gemini`, `~/.local/bin` identical before/after |
| S4 | No regression | `cargo test -q`, `mise run test-all`, `cd data-ml && uv run pytest -q`, `hkit verify --diff --ratchet --layer all` green; `crate_count == 2`; every touched `.rs` ≤ 750 formatted lines |

## 6. Non-Goals

- No archetype taxonomy, no `archetype:` key, no per-archetype defaults.
- No project identity, no `projects:` array, no `PathCommandRule.project`, no `/`-separated library or receipt keys.
- No `.storage/` namespacing of receipts, library or self-improvement.
- No new subcommand (`bootstrap`); if detection is ever added it extends `hkit init`.
- No change to what `install-user` installs; no promotion to the global layer.
- No LLM-generated config or skills; no MCP work.

## 7. Disposition of the 2026-12-06 verdict

| Finding | Disposition |
|---|---|
| Q1 `project:` / `projects:` — dead abstraction | Accepted. Both cut; identity deferred (§6). |
| Q2 archetypes decide nothing | Accepted. Taxonomy cut; replaced by the five properties in §3. |
| Q3 open `stacks` weakens the gate | Accepted, with the whole blocker list in §2 E1–E6 and I2/I4. |
| Q3 `.hkit/packs/` vs `<repo>/packs/` | Accepted. Only `<repo>/packs/` exists; the doc no longer names `.hkit/packs/`. |
| Q3 exit `2` on verify | Accepted. I4 now follows `CONVENTIONS.md:22`. |
| Q4 per-project `.storage/` | Accepted. Cut; §2 records why it breaks ingestion. |
| Q5 "≥ 2 projects" promotion rule | Accepted. Cut; owner decision, stated in §4. |
| R2 parallel `hkit bootstrap` | Accepted. Cut; detection, if ever, extends `init`. |
| R4 `self_improve.py` reads Gold | Accepted as a factual error in rev. 1 (`self_improve.py` reads EvalPipeline runs and `eval_report.json`); §2.4 and T04 cut. |
| R5 `--layer contract` in AC-1 | Accepted. S1 forbids it. |

Revision 2 was also judged `FAIL` (2026-12-06). Accepted from that round: T03/`detect.rs`/`--dry-run` and `hkit doctor` additions cut; AC-2's impossible receipt claim removed; the `T01/T02` split collapsed into one compiling slice; `outcome_counting` made a fail-closed enum; the false "unreachable" claim about `scoped_receipts` replaced by a real fail-closed path (`scoped_receipts_satisfied -> false`, no receipt recorded) with `hook.rs` left untouched; `manifests` added to packs so diff filtering keeps `Cargo.toml`/`pyproject.toml`; §8 no longer says the fixture goes green after one slice.

## 8. Decision

Nothing is approved by this document. The gate is S1–S2 measured on the Go fixture and written to `docs/reports/`, without the contract-layer shortcut. The order is T00 (measure the failure with no code change), then T01 (the one atomic slice), then S3–S4. If T00 shows the fixture already green, the spec is dropped; if T01 leaves a failure not listed in §2, the spec is rewritten rather than patched.
