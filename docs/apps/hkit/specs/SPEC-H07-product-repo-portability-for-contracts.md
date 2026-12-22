---
type: Spec
id: SPEC-H07
title: Product-Repo Portability for Contracts, RED Markers and the Slop Ratchet
description: Fixes found by the SPEC-H06 dogfood on alti. ATR documents become an acceptance source, the vision file and slop scan roots come from harness.yaml, the TypeScript RED markers match vitest, and CLI probes can set environment variables.
rag_index: false
tags: [spec, contract, atr, portability, ratchet, red, cli, dogfood, alti]
related:
  - docs/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md
  - harness.yaml
  - crates/hkit-core/src/contract.rs
  - crates/hkit-cli/src/contract.rs
  - crates/hkit-cli/src/verify.rs
  - packs/typescript.json
updated: 2026-11-26T12:30:00Z
horizon: V1
adrs: [ADR-H04]
surfaces: [cli]
acs:
  AC-1: "A spec with atrs: [ATR-005] resolves docs/atrs/ATR-005-*.md (zero or several matches is HG-DOC-DANGLING), and every gate ID declared in that ATR's table rows becomes an acceptance ID of the spec."
  AC-2: "A bare gate ID such as ATR-T01 in a test file counts as a citation of the ATR that declares it; in a repo with ATR documents, a cited gate ID that none of them declares is HG-AC-ORPHAN (a repo without docs/atrs ignores gate tokens); a declared gate of a non-legacy spec that no test cites is HG-AC-UNCOVERED."
  AC-3: "A spec passes HG-DOC-CONTRACT-MISSING with a non-empty acs map, a non-empty atrs list, or both. Task acs accept AC-n and ATR gate IDs."
  AC-4: "harness.yaml contract.vision names the horizon file (default VISION_AND_MVP.md); horizons are read from it; a missing configured file is HG-CONTRACT-IO."
  AC-5: "harness.yaml slop_budget.scan_roots, when set, replaces the built-in slop scan roots; when absent the current roots apply unchanged."
  AC-6: "packs/typescript.json red_assertion_markers match real vitest output for a failed expect and for a todo stub."
  AC-7: "A CLI probe may carry env (a string map) that is added to the probe's environment."
  AC-9: "A spec with status: draft gets every contract check except HG-AC-UNCOVERED; status: active (the default) gets all of them; any other status value is HG-DOC-CONTRACT-MISSING."
  AC-10: "A test citation of a spec listed in contract.legacy is ignored, not reported as HG-AC-ORPHAN."
delivery: implemented-unverified
---

# SPEC-H07 — Product-Repo Portability for Contracts, RED Markers and the Slop Ratchet

> **Baseline:** `main` @ `e027cea` (SPEC-H06 merged). **Horizon:** V1. **Source:** the SPEC-H06 dogfood audit on `alti` (worktree `dogfood-h06-audit` @ `420b2d4`, 2026-11-26).

## 1. Problem

The SPEC-H06 gates work on `alti`: 6 real CLI probes passed, a negative control failed as expected, and `comment_slop` flagged real banners. But the contract and the ratchet still assume the agent-harness layout:

1. **ATRs are ignored.** `alti` already traces acceptance to tests through ATR documents: 68 gate IDs declared in table rows (`| **ATR-A01** | ...`), 42 of them (62%) cited by tests as bare IDs, 0 orphans. SPEC-H06 only knows `acs:` in the spec and `SPEC-ID:AC-n` citations, so all 7 `alti` specs fail with HG-DOC-CONTRACT-MISSING.
2. **The vision file is hardcoded** to `VISION_AND_MVP.md`; `alti` has none, so the layer fails with HG-CONTRACT-IO.
3. **The slop ratchet scans only agent-harness roots** (`is_slop_scan_path`, `crates/hkit-cli/src/verify.rs:182`: `crates`, `adapters`, `src`, `data-ml/src`, `harness/scripts`). In `alti` it skips `altpay/`, `common/`, `etl/`, `scripts/` and `web/`: 64 comment hits counted against about 163 candidates. This also breaks CONVENTIONS B4.
4. **TypeScript RED markers are wrong for vitest.** Real vitest output is `AssertionError: expected 1 to be 2` and `Error: todo`; the pack lists `expect(received)` and `error: todo`, so every TypeScript RED proof in `alti` would fail with HG-RED-UNPROVEN.
5. **Probes cannot set environment variables**, so `alti` scripts need an `env PYTHONPATH=.` argv wrapper.
6. **Writing a spec breaks verify for the whole repo.** Found while authoring this spec: once a new spec is tracked in a repo that has `docs/tasks/`, its ACs are HG-AC-UNCOVERED (no tests or briefs exist yet), so `--layer all` fails and the commit gate blocks every commit. The SPEC-H06 flow is spec first, tests later, but the contract demands the tests at the spec's first commit.
7. **Citations of a legacy spec are orphans.** Found by the T06 worker: a test citing `SPEC-H07:AC-7` while SPEC-H07 is in `contract.legacy` is HG-AC-ORPHAN, because skipped specs register no ACs. Citations of a skipped spec must be ignored.

## 2. Target Behavior

### 2.1 ATRs as an acceptance source
- Spec frontmatter gains `atrs: [ATR-005]`. Each ID resolves by glob to exactly one `docs/atrs/<ID>-*.md`.
- Gate IDs are declared by table rows whose first cell is a bold gate ID: `| **ATR-K01** | ...`. A gate ID is `ATR-` followed by one or more ASCII uppercase letters and one or more digits. ATR document IDs (`ATR-005`, digits only) are never gate IDs.
- Citations: any gate ID token in a test file, with a word boundary on both sides. Gate IDs are globally unique, so no spec prefix is needed.
- Coverage: for a non-legacy spec, each gate of each listed ATR must be cited by a test, and covered by a task brief whose `acs` lists it (same OR rule as SPEC-H06). Gate IDs that only legacy specs reach are not checked, so a repo can adopt one spec at a time.
- `acs` (SPEC-H06 style) and `atrs` may be combined. A spec needs at least one non-empty acceptance source.

### 2.2 Configuration
```yaml
contract:
  legacy: [...]
  vision: docs/VISION.md            # optional, default VISION_AND_MVP.md
slop_budget:
  scan_roots: [altpay, common, etl, src, scripts, web/src]   # optional
```
`scan_roots` entries are repo-relative path prefixes; tests are still excluded by the existing rules. Old binaries reject unknown keys (`deny_unknown_fields`), so a repo sets these keys only after `hkit` is rebuilt (the SPEC-H06 T03a lesson).

### 2.3 Draft specs
Spec frontmatter gains `status: draft | active` (default `active`). A draft spec gets every check except HG-AC-UNCOVERED: references must resolve and the acceptance source must exist, but coverage is not required yet. The spec's last task flips it to `active`. Until T03 lands, SPEC-H07 sits in `contract.legacy` (bootstrap), and T07 removes it from there.

### 2.4 RED markers and probes
- `packs/typescript.json` `red_assertion_markers` becomes `["AssertionError", "Error: todo", "expect(received)", "error: todo"]` (vitest first, then the existing bun/jest markers).
- A probe may carry `env: {PYTHONPATH: "."}`, merged over the inherited environment after `NO_COLOR=1`.

## 3. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `packs/typescript.json` | AC-6 | — | vitest throwaway run shows both markers (coordinator) + `cargo test --workspace` |
| **T02** | `schemas/spec_contract.schema.json` (spec `atrs`, `status` enum draft/active; task `acs` pattern `^(AC-[0-9]+\|ATR-[A-Z]+[0-9]+)$`), `schemas/harness_config.schema.json` (`contract.vision`, `slop_budget.scan_roots`), `crates/hkit-core/src/config.rs` (`ContractConfig.vision: Option<String>`, `SlopBudget.scan_roots: Vec<String>`, both `#[serde(default)]`), `data-ml/tests/test_contracts.py` | AC-3, AC-4, AC-5 | — | `cargo test -p hkit-core config` + `cd data-ml && uv run pytest -q tests/test_contracts.py` |
| **T03** | `crates/hkit-core/src/contract.rs`, `crates/hkit-core/src/contract_tests.rs` (`ContractInputs.atrs: Vec<(String, String)>`, gate parsing, citations, coverage, acceptance-source rule, `status: draft`, legacy citations ignored) | AC-1, AC-2, AC-3, AC-9, AC-10 | T02 | `cargo test -p hkit-core contract` |
| **T04** | `crates/hkit-cli/src/contract.rs`, `crates/hkit-cli/src/contract_tests.rs` (read `docs/atrs/*.md` and `contract.vision`) | AC-1, AC-4 | T03 | `cargo test -p hkit-cli contract` |
| **T05** | `crates/hkit-cli/src/verify.rs`, `crates/hkit-cli/src/verify_tests.rs` (`is_slop_scan_path` takes the configured roots) | AC-5 | T02 | `cargo test -p hkit-cli verify` |
| **T06** | `data-ml/src/hkit_data/verify_cli.py`, `data-ml/tests/test_verify_cli.py` (probe `env`) | AC-7 | — | `cd data-ml && uv run pytest -q tests/test_verify_cli.py` |
| **T07** | `docs/tasks/SPEC-H07/*.md`, `docs/INDEX.md`, `harness.yaml` (drop SPEC-H07 from `contract.legacy`), this spec (execution log), `CLAUDE.md` if the module map changes; rebuild and reinstall `hkit`; alti dogfood setup (coordinator) | — (dogfood result recorded in §6) | all | `hkit verify --layer contract` here and in the alti dogfood worktree; `mise run test-all` |

Parallel waves: {T01, T02, T06}, then {T03, T05}, then {T04}, then {T07}. Serial chains: core `contract*.rs` T03; CLI `contract*.rs` T04; `config.rs` T02 only.

## 4. Non-Goals

- No change to `alti` itself beyond its dogfood worktree.
- No UI snapshot producer change (the `alti` producer sends selectors only; a suggestion for `alti`).
- No `DESIGN.md` prose parsing for the judge (a suggestion for `alti`: add `- **identity**: ...` lines).
- No comment-slop listing command and no fix for the duplicated finding lines in `hkit verify` output (tracked separately).

## 5. Design

The CLI surface gains only `harness.yaml` keys; no new flags. Output stays one line per finding.

```yaml probes
- argv: ["hkit", "verify", "--help"]
  expect: help
- argv: ["hkit", "route", "--pool", "bulk_coder", "--repo", "."]
  expect: ok
  json: true
- argv: ["hkit", "doctor", "--repo", "/nonexistent"]
  expect: fail
```

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01 (coordinator), T02, T06 | `opencode/hy4-flash-free` |
| 2 | T03, T05 | `opencode/hy4-flash-free` |
| 3 | T04 | `opencode/hy4-flash-free` |
| 4 | T07 (coordinator) | — |

Issues found during execution:

- Authoring this spec in a repo with `docs/tasks/` failed `--layer all` with 8 HG-AC-UNCOVERED and blocked commits -> `status: draft` (AC-9); SPEC-H07 sat in `contract.legacy` until T07.
- Citing SPEC-H07 while it was legacy was HG-AC-ORPHAN and blocked the T02 and T06 commits -> legacy citations ignored (AC-10); T07 restored the citations.
- Adding `ContractInputs.atrs` broke the CLI struct literal (owned by T04); T03 added one placeholder line with approval.
- On a clean tree `hkit verify` runs every stack, and 22 root Python files fail `ruff format --check` on `main` as well (pre-existing, not fixed here).
- With configured `scan_roots`, `*.test.ts` / `*.spec.ts` files inside a root are not excluded (open).
- AC-8 (alti dogfood) was moved out of `acs`: it is an evaluation outcome, not an in-repo test; its result is recorded below.
- The agent-harness repo carries tests copied from alti that cite `ATR-T01`.. with no `docs/atrs/`: 11 HG-AC-ORPHAN -> gate tokens count only in repos that have ATR documents (T07 core fix, AC-2 reworded).

**alti dogfood result (AC-8, evaluation).** Worktree `/Users/shibuka/orca/workspaces/alti/dogfood-h06-audit`, branch `EduardoShibukawa/dogfood-h06-audit`, on top of alti `420b2d4`:

- `be6b811` adopts the contract: `contract.vision` = `harness/governance/GOV-002-implementation-roadmap.md` (its stage table gives horizons `1`..`5`), SPEC-003 gets `horizon: "2"`, `atrs: [ATR-002]`, `status: draft`, and the other six specs go to `contract.legacy`. Baseline `hkit verify --diff --layer contract`: exit 1 with exactly 5 HG-AC-UNCOVERED (ATR-A02..A06) and nothing else.
- `3beac24` (free-model worker, `opencode/hy4-flash-free`): adds one `# ATR-A0N` comment above each existing proving test in `tests/integration/test_altpay_rules.py`, adds no new tests, and flips SPEC-003 to `active`. Result: `hkit verify --diff --layer contract` exit 0, `uv run pytest -q tests/integration/test_altpay_rules.py` 17 passed. A negative control (removing the ATR-A02 citation) returned HG-AC-UNCOVERED.
- Slop ratchet with `scan_roots: [altpay, common, etl, src, scripts, web/src]`: `comment_slop` 119 (64 with the built-in roots), `duplicate_blocks` 44 (4), `suppression_count` 38 (31). The baseline had to be moved aside by hand because a scope change reads as a regression (SPEC-H08).
- Gaps reported by the worker: ATR-A04 (mixed-currency rejection) and ATR-A05 (more than 6 instalments, sum mismatch, past due dates) are cited but not fully asserted by the existing tests.
