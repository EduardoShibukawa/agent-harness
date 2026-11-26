# Report: SPEC-H05 Execution & Harness Usage (2026-11-25 → 11-26)

**Repository:** `/Users/shibuka/orca/agent-harness` (`main` @ `f2dc391`, **uncommitted** working tree)
**Scope:** How the harness behaved while SPEC-H05 (T00–T12) was executed, what remains open, and what to decide next.
**Data sources:** `.storage/harness/hook_events.jsonl` (12,669 events since 2026-11-25), `.storage/receipts/history.jsonl` (90 receipts today), Orca run `run_7a916d69bf95`, `cargo`/`bun`/`mise`/`hkit verify` runs on 2026-11-26.

---

## 1. Outcome

| Item | State |
|---|---|
| T00–T09 | Done by `opencode`/`hy4-flash-free` workers (only the first T05 dispatch failed; retried OK). |
| T10–T12 | Done by the Claude coordinator after the AGY orchestrator ran out of quota. |
| `cargo test --workspace` | 152 + 3 + 100 pass; `fmt`, `clippy -D warnings` clean; all files <= 750L. |
| `bun test adapters/` | 34 pass. |
| `hkit verify --diff --ratchet --layer all` | `PASS`. |
| `mise run test-all` | **1 red**: mutating-tools parity test (see 3.1). |
| Commit / merge | **Not done** (nothing committed). |

Delivered by T10–T12: Claude/AGY hook templates with `PostToolUseFailure`/`PostCompact`/`SessionStart`; append-only, atomic, backed-up user-level sync (`user_adapters.rs`); repo-local vs user-level dedup in `attach`; doctor checks for duplicates, drift, shim integrity and Codex trust (read-only); `adapters/codex_hooks.json`; `dsh_wrapper` retired.

## 2. Harness usage (2026-11-25 onward)

- **Volume:** 12,669 hook events (6,143 pre / 5,886 post / 640 stop); hosts: `antigravity` 9,088, `auto` (Claude/opencode path) 3,581.
- **Decisions:** 12,472 allow, **197 deny (1.6%)**.
- **Deny breakdown:** `HG-NO-VERIFY-BYPASS` 108, `HG-STOP-STALE-TREE` 34, `HG-STOP-VERDICT-FAIL` 31, `HG-BRONZE-READONLY` 15, `HG-LOOP-READ-3X` 7, `HG-STOP-EXPIRED-RECEIPT` 1, `HG-COMMIT-VERDICT-FAIL` 1.
- **Receipts:** 90 today, 71 PASS / 19 FAIL. The most recent FAILs (11–12 failed tests) were the legacy `harness/tests` contract failures triggered by touching `harness/**`; the next receipt was PASS after the change was backed out.

## 3. Findings and analysis

1. **`harness/**` edits trip 11 legacy tests that fail on `HEAD`.** `verify_rules` runs `pytest harness/tests/` whenever `harness/**` changes; `test_harness_contract.py`/`test_harness_install.py` still assert the old Makefile / `scripts/release.py` / `harness/hooks/` harness and fail at `HEAD`. Because gates are path-scoped, this stayed invisible until something under `harness/` was edited. It also blocks the legitimate fix for the parity test below (patch parked at `.storage/spec-h05/followup_mutating_tools_parity.patch`). The rewrite exists in E1-T03 (`87ca54d`), but that commit depends on E1-T01/T02 (`[tasks.judge]` → `hkit-judge`), so it cannot be taken alone. A dry-run `git merge-tree` of `hkit-e4-t03` into `HEAD` reports **no conflicts**.
2. **Parity test regression introduced by T05.** `MUTATING_TOOLS` moved to `hkit-core/src/hook_payload.rs` (and gained `notebookedit`, `notebook_edit`); `harness/eval.py` and its parity test still point at `hook_state.rs` and lack those two entries. No Rust test covers this, which is why T05/T06 passed.
3. **The installed `hkit` is stale.** `~/.local/bin/hkit` and `target/release/hkit` are both from 11-25 14:50, i.e. **before** SPEC-H05. Everything above was verified with a binary lacking sharded state, `HookHost::Claude/Codex`, the Rust tool spans and the new doctor. `.storage/loop_guard.json` is still a single 108 KB file and `hook_state.json` still carries `total_denies: 32` from the cross-session leak.
4. **`HG-NO-VERIFY-BYPASS` is ~55% of all denies, and the denies were correct.** Every one of the 167 events (11-23 → 11-26) carries the reason `blocked 'git commit -n'`, i.e. literal `--no-verify` attempts by agents; the offending flag is auditable from the reason text (an earlier draft of this report wrongly called them unauditable; corrected after the Opus review). The review of the rule found a real latent false positive instead: any short-flag cluster containing `n` was denied, including attached values such as `git commit -m"add thing"` or `-uno`. Fixed in `shell_policy.rs` (`short_cluster_has_n` stops at value-taking options) with a regression test.
5. **Test isolation flake fixed.** `tool_spans` tests used a private `ENV_LOCK` while `run_start` (which sets `TRACEPARENT`) ran under none; both now share `crate::tests::ENV_LOCK` (failed once before the fix; 15/15 clean runs after).
6. **Orchestration hygiene.** The Run was bound to the dead AGY session (`consumer_fenced`); it was taken over with `run-use` and T10–T12 marked completed (13 completed, 1 blocked auto-message task). Earlier findings 2–5 in `.storage/handoff_harness_findings.md` (state leakage, `ask` vs stop gate, `HG-COMMIT-VERDICT-FAIL` reason, worker-brief chunking) were **not** touched here.

## 3b. Opus review (`claude-opus-5-5`, read-only) — applied

Confirmed sections 1–3 (re-ran tests and `verify`). Applied before install: `atomic_write` now preserves file mode (`~/.claude/settings.json` is `0600`) and writes through symlinked dotfiles; the Codex template drops the `"*"` matcher (Orca's working Codex groups omit it; Codex matcher semantics are unverified); `migrate_legacy_loop_guard` runs under the lock and never overwrites a newer shard; empty shard dirs are collected; `doctor` runs `gc`; `config.rs` tests moved to `config_tests.rs` (350L, T02 target met). Known and left as-is: `hook.rs` 670L / `tool_spans.rs` 739L / `hook_state.rs` 723L exceed the SPEC's soft targets (still under the hard 750L); `trusted` in `doctor` means a `trusted_hash` entry exists (the hash is not recomputed); `serde_json` re-sorts keys of rewritten JSON (backup kept); when a template shrinks, surplus hkit groups are dropped and later groups shift; Codex payload fixtures were authored from schema, not captured live.

## 4. Recommended order

1. Commit SPEC-H05 on a branch (verify is `PASS`), then merge `hkit-e4-t03` (E1–E4; no conflicts in dry run).
2. Apply `followup_mutating_tools_parity.patch` → `mise run test-all` goes fully green; `harness/**` edits stop tripping legacy tests.
3. `cargo build --release`, reinstall `hkit`, run `hkit install-user`, then open `codex` once to approve the new hooks (`hkit doctor` prints this while `codex_hooks` is `untrusted`).
4. After `install-user`, run `hkit detach --repo .` here (repo-local copies would double-fire), then work through the open items of the E1–E4 handoff.

## 5. Execution log (2026-11-26, after this report was first written)

- **Branch `EduardoShibukawa/spec-h05`** (from `main` @ `f2dc391`, not pushed, `main` untouched): docs/fixtures → SPEC-H05 implementation → merge of `hkit-e4-t03` (E1–E4, no conflicts) → parity patch + typed exceptions in `judge_cascade.py`. The merge made the suppression ratchet fail (`HG-RATCHET-SUPPRESSIONS` 0→5 from E1-T02's `# noqa: BLE001`); the five broad excepts were replaced by typed ones, so the ratchet stays at 0.
- **Gates on the integrated tree:** `mise run test-all` fully green (harness 52, python 112, adapters 25, catalogs 11, data-ml 267, rust 153+3+101); `hkit verify --diff --ratchet --layer all` PASS. One unexplained single `verify` FAIL (1 of 241 tests, output not captured) did not reproduce in 4 re-runs.
- **Installed:** release rebuilt; `~/.local/bin/hkit` replaced (old binary kept as `hkit.prev`); `hkit install-user` ran on the real `$HOME` (backups `*.hkit.bak`; `~/.claude/settings.json` kept `0600`). Per-event group indices of every pre-existing Claude/Codex hook are unchanged and hkit groups were appended after them. `hkit detach .` removed this repo's repo-local copies (`doctor` duplicates `[]`, drift `[]`).
- **Still manual:** `codex_hooks` is `untrusted` until `codex` is opened once interactively and the new hooks are approved.

## 6. Not verified

Codex trust behavior is judged from `config.toml` layout in the SPEC-H05 probes, not from a live Codex session; Codex matcher semantics (the template omits the matcher, like Orca's own groups); the unexplained one-off `verify` FAIL above.
