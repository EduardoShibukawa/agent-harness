---
type: Spec
id: SPEC-H57
title: Stop Code Quality Runs After an Auto-Verify Allow
description: "With `completion_proof: deny` (default `always` mode) a missing or stale receipt makes the raw stop decision `HG-STOP-NO-RECEIPT`; `with_code_quality` lets that deny win and skips the check, then `end_gate` auto-verifies (or reuses scoped receipts) and allows, so code quality is never checked at that stop. Re-run the code-quality check when `end_gate` turns such a deny into an allow."
rag_index: false
tags: [spec, stop-gate, code-quality, end-gate, completion-proof]
related:
  - docs/specs/SPEC-H53-code-quality-at-stop.md
  - docs/specs/SPEC-H56-stop-quality-counts-only-regressions.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2]
---

# SPEC-H57 — Code Quality After an Auto-Verify Allow

> **Baseline:** branch `EduardoShibukawa/analisar-estado-agent-harness` at `065ecf8` (SPEC-H56 merged). **Source:** SPEC-H53 §7 known gap. **Review:** Antigravity `.storage/handoff/spec-h57-review.md` (PASS-with-fixes); F1–F5 applied.

## 1. Context — evidence

1. `hook_state.rs:611-616` builds `raw = stop_quality::with_code_quality(repo, modes, run_hook_stop(..))`. `with_code_quality` (`stop_quality.rs:148-154`) returns `raw` unchanged when it is a Deny whose group mode is Deny: with `completion_proof: deny`, `HG-STOP-NO-RECEIPT` / `HG-STOP-STALE-TREE` / `HG-STOP-EXPIRED-RECEIPT` (and a stale `HG-STOP-VERDICT-FAIL` / `HG-STOP-ZERO-TESTS`) skip the check (SPEC-H53 §2 item 1, by design: a real deny wins).
2. `hook_state.rs:626-632` then calls `end_gate::resolve_default(repo, raw, "HG-STOP")`. `end_gate::resolve` turns those denies into an Allow: `HG-STOP-SCOPED-RECEIPT` (receipt mode, or `always` mode with scoped receipts covering the tree, `end_gate.rs:150-174`) or `HG-STOP-AUTO-VERIFY-PASS` (`end_gate.rs:232-243`, including the stale verdict-fail re-run).
3. Result: the first stop after an edit usually has no receipt for the new tree, so in the default config (`completion_proof: deny`, `always`) the stop allows after tests pass and the code-quality check never runs. SPEC-H53/H56 only bite when a receipt for the current tree already exists.
4. Ordering matters for the stop-gate cap (`hook_state.rs:633+`, 2 denies per tree): running code quality *before* verification would let a persistent quality deny reach the cap's third-stop allow without any verification. Running it *after* an end-gate allow keeps "verify first, then quality", and a quality deny there is capped like any other.

## 2. Design Gate (deepest-module plan)

1. `stop_quality.rs`: extract `fn deny_wins(modes: &features::FeatureModes, raw: &HookDecision) -> bool` (raw is Deny and `features::mode(modes, features::group_for_rule(&raw.rule_id)) == Mode::Deny`, today's test), and move the body of `with_code_quality` after that test (including the `code_quality == Mode::Off` early return) into `fn run_code_quality(repo: &Path, modes: &features::FeatureModes, base: HookDecision) -> HookDecision`. `with_code_quality` returns `raw` when `deny_wins(modes, &raw)`, else `run_code_quality(repo, modes, raw)`; behaviour unchanged.
2. `stop_quality.rs`: new `pub(crate) fn after_verify(repo: &Path, modes: &features::FeatureModes, raw: &HookDecision, resolved: HookDecision) -> HookDecision`. It returns `run_code_quality(repo, modes, resolved)` iff `resolved.decision == Decision::Allow` **and** `deny_wins(modes, raw)` (the check was skipped for `raw`); otherwise `resolved` unchanged. It calls `run_code_quality`, not `with_code_quality`, so dropping the `Allow` condition is observable (a denied `resolved` gets overwritten). No second run when the check already ran on `raw` (raw Allow, or raw `HG-STOP-CODE-QUALITY` passed through); no run when `end_gate` still denies; `code_quality: off` is a no-op.
3. `hook_state.rs` (at 740 lines; net growth ≤ 4 lines, no other change): bind `let (decision, shadowed) = if ...`. In the `completion_proof == Deny` branch call `end_gate::resolve_default(repo, raw.clone(), "HG-STOP")`, pass the result through `crate::stop_quality::after_verify(repo, modes, &raw, resolved)`, and apply `stop_rule_mode(modes, &checked).unwrap_or((checked, None))` (same idiom as `hook_stop.rs:138`); the other branches give `(raw, None)`. Return `(decision, shadowed)` on both the `!scoped` exit and the `Decision::Allow` exit (which removes `stop_gate.json`), so `code_quality: shadow` yields `(allow HG-STOP-OK, Some(HG-STOP-CODE-QUALITY))` and still clears `stop_gate.json`. Any Deny has `shadowed == None` and flows into the stop-gate cap like any other.
4. Known limits, accepted: the `HG-DONE` path (`end_gate::receipt_gate`, worker_done / git commit) does not call `with_code_quality` at all; the empty-stdin Antigravity fallback (`hook_stop.rs:136-139`) calls `run_hook_stop` directly. Both stay as is (follow-up if needed).

## 3. Acceptance Criteria

- **AC-1 (`after_verify` unit).** `// SPEC-H57:AC-1` in `crates/hkit-cli/src/stop_quality_cap_tests.rs`, repo from `git_repo_flat` (uncommitted 50-line `giant()`), modes `code_quality: Deny, completion_proof: Deny`:
  - raw `deny HG-STOP-NO-RECEIPT`, resolved `allow HG-STOP-AUTO-VERIFY-PASS` → `HG-STOP-CODE-QUALITY` deny naming `app.py`;
  - same raw, resolved `deny HG-STOP-VERIFY-ERROR` → resolved unchanged (rule id and decision);
  - raw `allow HG-STOP-OK`, resolved `allow HG-STOP-OK` → unchanged (no second check even though `app.py` has findings);
  - raw `deny HG-STOP-CODE-QUALITY`, resolved the same → unchanged;
  - modes `code_quality: Off` with the first pair → unchanged Allow.
- **AC-2 (wired in the stop).** `// SPEC-H57:AC-2` in `stop_quality_cap_tests.rs`: flat temp git repo (no `src/`, `.gitignore` containing `.storage/`, like `git_repo_flat`) whose `harness.yaml` sets `stacks: [python]`, `verify_commands: { python: [./pass.sh] }` (executable `pass.sh` printing `1 passed`) and `features: {code_quality: deny, completion_proof: deny}`; a committed clean root `app.py`, the uncommitted 50-line `giant()`, and a scoped receipt seeded for `"./pass.sh"` on the current tree (`scoped_receipts::record_pre_tree_hash` + `record_scoped_receipt(.., true, true)`, as `end_gate_tests.rs` `seed_scoped_receipt`), so `end_gate` allows with `HG-STOP-SCOPED-RECEIPT` without spawning. Under the `EnvOff` guard (`HKIT_AUTO_VERIFY=0`, `ENV_LOCK`):
  - precondition: `run_hook_stop(repo, 3600).rule_id == "HG-STOP-NO-RECEIPT"` (proves the gap path);
  - with a scoped payload (`session_id` `s-h57`, `require_dirty: true`), `evaluate_stop_with_cap` denies `HG-STOP-CODE-QUALITY` twice and allows on the third stop (same tree, cap);
  - in a fresh session that first got one deny (so its `stop_gate.json` exists), modes with `code_quality: Shadow` return an Allow (`HG-STOP-OK`) plus `Some` shadowed `HG-STOP-CODE-QUALITY`, and that session's `stop_gate.json` is removed.
- Existing tests stay green, in particular `end_gate_tests.rs` (`receipt_mode_passes_code_quality_deny_through_unchanged`, `always_mode_*`) and the SPEC-H53/H56 cap tests.

## 4. Non-Goals

- No change to `end_gate.rs`, `run_hook_stop`, `quality_regressions`, the cap, `receipt_gate` / `HG-DONE`, or the checks inside `run_code_quality`.
- No new rule id; no new config key.

## 5. Tasks

| Task | ACs | Touch | Model |
|---|---|---|---|
| T01 | AC-1, AC-2 | `crates/hkit-cli/src/stop_quality.rs` (`deny_wins`, `run_code_quality`, `after_verify`), `crates/hkit-cli/src/hook_state.rs` (`evaluate_stop_with_cap` decision binding only, ≤ 4 net lines), `crates/hkit-cli/src/stop_quality_cap_tests.rs` | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |

## 6. Verification (fail-closed)

`timeout 900 cargo fmt --all -- --check && timeout 900 cargo clippy --workspace --all-targets -- -D warnings && timeout 900 cargo test -q`; `hook_state.rs` ≤ 750 lines formatted. Coordinator merge gate: `hkit verify --diff --tier3` in the worker worktree plus hand-made mutants: remove the `after_verify` call; drop `resolved.decision == Allow`; drop `deny_wins(modes, raw)`.

## 7. Outcome

Merged 2026-12-08 (session 7): T01 `df0fb4e` (cherry-pick of `1bebcb1`, worker `ctx_46d68e1c3bc3`): `deny_wins` + `run_code_quality` extracted, `after_verify` added, `evaluate_stop_with_cap` carries `(decision, shadowed)` (`hook_state.rs` 740 → 742 lines). Tier3 on the slice: 10 mutants, 10 caught, 0 missed. Hand mutants all killed: `after_verify` call removed, `Allow` condition dropped, `deny_wins(raw)` dropped. Gate green (fmt, clippy `-D warnings`, 468 hkit-cli tests).
