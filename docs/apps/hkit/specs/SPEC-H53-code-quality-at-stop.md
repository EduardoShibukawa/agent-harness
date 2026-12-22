---
type: Spec
id: SPEC-H53
title: Code Quality and Ruff at Stop When code_quality Is Deny
description: "LiveBench v3: with code_quality in deny mode but completion_proof off, the session ends with 9 ruff errors and MaxFn 59, because code_quality only gives PostToolUse hints and the stop gate never consults it. Give code_quality its own bounded stop check over the changed files: the existing pure quality findings plus ruff on changed Python files."
rag_index: false
tags: [spec, stop-gate, code-quality, ruff, livebench]
related:
  - docs/specs/SPEC-H51-livebench-local-fixes.md
  - docs/specs/SPEC-H52-no-tests-and-flat-slop-roots.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3]
---

# SPEC-H53 — Code Quality and Ruff at Stop

> **Baseline:** branch `EduardoShibukawa/analisar-estado-agent-harness` after SPEC-H52 (needs H52 T02's flat-root slop scope). **Source:** LiveBench report `msg_8896f5d081ce` §3.2. **Owner approval:** 2026-12-08 (session 4).

## 1. Context — evidence

1. `06_code_quality_only` closed with 9 ruff errors and MaxFn 59. `code_quality` acts only through `post_quality.rs` (`dispatch_quality_hints`, PostToolUse `additionalContext`). At stop, `hook_state.rs` `evaluate_stop_with_cap` (≈ line 577) runs `run_hook_stop`; its `HG-STOP-*` ids belong to `completion_proof`, so with that group off `stop_rule_mode` lets the stop through and nothing checks quality.
2. The python pack runs `uv run ruff check .` only inside `hkit verify`, which only runs at stop when `completion_proof` is deny. LiveBench task repos have no `pyproject.toml` (`run_one.py --hkit-adapt-stack` injects stacks itself), and `ruff` on `PATH` is what its scorer (`code_quality.py` `_run_ruff`) uses.
3. `post_quality.rs` already has the pure `quality_findings` (function length > 45, nesting > 4, suppressions, intra-file duplicate blocks) used by the PostToolUse hint.
4. `hook_state.rs` is 738 lines: it gets one call, nothing more.

## 2. Design Gate (deepest-module plan)

1. New `crates/hkit-cli/src/stop_quality.rs` with `pub(crate) fn with_code_quality(repo: &Path, modes: &FeatureModes, raw: HookDecision) -> HookDecision`:
   - returns `raw` unchanged when `code_quality` is `off`, or when `raw` is a Deny whose group mode is Deny (a real completion_proof/safety deny wins);
   - otherwise collects changed files (`git status --porcelain -z`: modified, added, untracked; at most 20), keeps non-test files in slop scope (`verify::is_slop_scan_path` with the configured `scan_roots`) with extensions `py|rs|ts|tsx|js|jsx`, reads each, and runs `post_quality::quality_findings`;
   - if any kept file is `.py` and `ruff` is on `PATH`, runs `ruff check --quiet --output-format concise <py files>` in `repo`; each non-empty output line is a finding. Missing `ruff` is skipped silently (this group is advisory-strength, never a safety gate);
   - with findings, returns `HookDecision::deny("HG-STOP-CODE-QUALITY", "<n> code-quality findings in changed files: <first 5, one per line>", "Fix these findings (split long functions, reduce nesting, fix ruff errors), then finish again.")`; with none, returns `raw`.
2. `hook_state.rs`: the single change is `None => run_hook_stop(repo, max_age_secs)` → `None => stop_quality::with_code_quality(repo, modes, run_hook_stop(repo, max_age_secs))`. `stop_rule_mode` then handles shadow/off for the new id, and the existing `stop_gate.json` cap (2 denies per tree, 5 consecutive `stop_hook_active`) bounds retries.
3. `feature_catalog.json`: register `HG-STOP-CODE-QUALITY` in the `code_quality` group (so `group_for_rule` does not fall back to `Safety`, which would always deny).
4. If `end_gate::resolve_default` would swallow or re-verify a `HG-STOP-CODE-QUALITY` deny when `completion_proof` is deny, it must pass it through unchanged; check `end_gate.rs:150-245` and adjust only if a test proves it is needed.

## 3. Acceptance Criteria

- **AC-1 (findings deny at stop).** `// SPEC-H53:AC-1` in a new `crates/hkit-cli/src/stop_quality_tests.rs`: in a temp git repo with `features: {code_quality: deny, completion_proof: off}` and an uncommitted root `app.py` holding a 50-line function, `with_code_quality` turns an Allow `raw` into `HG-STOP-CODE-QUALITY` whose reason names `app.py`. A test file with the same function (`test_app.py`) yields `raw` unchanged. `code_quality: off` yields `raw` unchanged. A raw `HG-STOP-VERDICT-FAIL` deny with `completion_proof: deny` is returned unchanged.
- **AC-2 (ruff).** `// SPEC-H53:AC-2` in the same file: with a fake `ruff` script first on `PATH` (prints `app.py:1:1: F401 unused import`, exits 1), a clean `app.py` yields `HG-STOP-CODE-QUALITY` with that line in the reason. With no `ruff` on `PATH` and a clean file, `raw` is unchanged. Tests that change `PATH` take `ENV_LOCK` once.
- **AC-3 (mode and cap wiring).** `// SPEC-H53:AC-3` in `hook_state_tests.rs` or a new test file: through `evaluate_stop_with_cap`, `code_quality: shadow` lets the stop through and returns the shadowed `HG-STOP-CODE-QUALITY`; `deny` denies it; a third stop on the same tree is allowed by the existing cap. `features::group_for_rule("HG-STOP-CODE-QUALITY") == Group::CodeQuality`.

## 4. Non-Goals

- No `ruff` install or `uvx` fallback; no ruff rule selection (ruff reads the project's own config).
- No change to `hkit verify`, the python pack, stack detection, or the PostToolUse hint.
- No new retry cap; no change to `BUILTIN_SLOP_ROOTS`.

## 5. Tasks

| Task | ACs | Touch | Model |
|---|---|---|---|
| T01 | AC-1, AC-2 | new `crates/hkit-cli/src/stop_quality.rs`, new `crates/hkit-cli/src/stop_quality_tests.rs`, `crates/hkit-cli/src/main.rs` (mod line), `crates/hkit-cli/src/post_quality.rs` (`quality_findings` at :121 becomes `pub(crate)`, nothing else), `crates/hkit-core/src/feature_catalog.json` | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |
| T02 | AC-3 | `crates/hkit-cli/src/hook_state.rs` (one call), a hook-state test file, `crates/hkit-cli/src/end_gate.rs` only if AC-3 proves it necessary | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |

Both start after SPEC-H52 T02 merges. T02 after T01.

## 6. Verification (fail-closed)

`timeout 900 cargo fmt --all -- --check && timeout 900 cargo clippy --workspace --all-targets -- -D warnings && timeout 900 cargo test -q`; every touched non-test file ≤ 750 lines.

## 7. Outcome

Merged 2026-12-08 (session 6): T01 `0e067f9` (`stop_quality.rs`, `quality_findings` pub(crate), catalog id) + `810c969` (porcelain `-z` renames: the old path is its own NUL entry) + `fbd9421` (pure `parse_porcelain_z`, R/C in either status column); T02 `3992de9` (pure move: `ruff_findings`) + `ac02ec5` (`with_code_quality` wired in `evaluate_stop_with_cap`) + `c815e9b` (§2 item 4: in `completion_proof_auto_verify: receipt` mode, `end_gate::resolve` allowed `HG-STOP-SCOPED-RECEIPT` over a `HG-STOP-CODE-QUALITY` deny; it now passes through, after the tampered-receipt check). Coordinator mutation checks all killed: rename skip removed, R/C first-column only, findings ignored, ruff lines dropped, end_gate pass-through removed, the `hook_state` call removed. The first rename test (`207c48a`) let the skip-removal mutant survive and was replaced by unit tests on the pure parser. 432 hkit-cli tests green.

Known gap (out of scope, for a follow-up spec): with `completion_proof: deny` in the default `always` mode, a `HG-STOP-NO-RECEIPT` deny wins by design (§2 item 1), so `with_code_quality` does not run; `end_gate` then auto-verifies and allows, and code quality is never checked at that stop.
