---
type: Spec
id: SPEC-H48
title: Drop a Foreign VIRTUAL_ENV Before Launching an Agent
description: "Stop a VIRTUAL_ENV activated in another worktree from leaking into agent sessions (136 uv warnings in 97 sessions, all in agent_harness), by removing it and its bin directory from the agent's environment in the hkit agent shim and the feature_ab runner when it does not belong to the session's repository."
rag_index: false
tags: [spec, environment, agent-shim, agentsview-a2]
related:
  - docs/specs/SPEC-H24-install-portability-and-trace-attribution.md
  - docs/specs/SPEC-H42-bronze-os-layer.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2]
---

# SPEC-H48 — Drop a Foreign VIRTUAL_ENV Before Launching an Agent

> **Baseline:** `main` @ `15f34f8`. **Source:** AgentsView handoff item A2, plus the coordinator's own read-only query of `~/.agentsview/sessions.db` (2026-12-08).

## 1. Context — evidence

1. **136 findings in 97 sessions** (2026-11-22 → 2026-12-08), all in `agent_harness`, all real work (none in `feature_ab`/`egd` temp clones). Each one is uv's warning: `` `VIRTUAL_ENV=<path>` does not match the project environment path `.venv` and will be ignored ``. Leaked paths:

| leaked VIRTUAL_ENV | findings |
|---|---:|
| `…/workspaces/agent-harness/h39-orch/.venv` | 52 |
| `/Users/shibuka/orca/agent-harness/.venv` (main checkout) | 51 |
| `…/workspaces/agent-harness/h39-t04/.venv` | 20 |
| `…/workspaces/agent-harness/h39-pin-t06/.venv` | 8 |
| `…/workspaces/agent-harness/e5-orchestrator/.venv` | 5 |

2. **Cost.** uv ignores the foreign venv, so commands still work. But each warning lands in tool output that the agent reads and AgentsView counts as friction. An activated venv also puts `<venv>/bin` first on `PATH`, so a bare `python`/`pytest` silently runs another worktree's interpreter and packages.
3. **One choke point.** Every shimmed agent (`claude`, `codex`, `opencode`, `pi`, `dsh`; `hkit install-user`) starts through `adapters/agent_shim.ts` `main()` (`:143-162`). It spawns the real agent with the inherited environment (`run`, `:130-141`). `harness/feature_ab/runner.py` `build_env` (`:82-88`) filters only `HKIT_*`/`ORCA_*`.

## 2. Design Gate (deepest-module plan)

1. **Shim** (`adapters/agent_shim.ts`, 164L). Add `dropForeignVenv(env, cwd, topLevel)`, called in `main()` (`:146`) right after the `UTILITY` gate (`:154`). Utility calls stay silent, and every agent session path after that gets the cleaned env. The opt-out is `HKIT_KEEP_VENV=1`. Both sides are canonicalized: `safeReal` is realpath with a `path.resolve` fallback, so a deleted venv is still caught, and the containment test is boundary-aware. When `VIRTUAL_ENV` is set and `realpath(VIRTUAL_ENV)` is **not** inside the git top-level of `cwd` (from `git rev-parse --show-toplevel`; if that fails, use `cwd` itself):
   - delete `VIRTUAL_ENV`;
   - remove every `PATH` entry equal to `<VIRTUAL_ENV>/bin`;
   - print one line to stderr: `hkit: dropped foreign VIRTUAL_ENV=<path>`.

   A `VIRTUAL_ENV` inside the repo is kept untouched. Errors fail open (the env is left as is).
2. **Runners** (`harness/feature_ab/runner.py` `build_env`, `:82-88`, and `harness/feature_ab/pi_host.py` `pi_env`, `:22-32`). Drop `VIRTUAL_ENV` and its `bin` entry on `PATH` the same way. Agents in temp clones never need the coordinator's venv.
3. **Untouched:** the Bronze OS wrap (`osWrap`), the gates' order, `hkit run wrap`, `.venv` creation.

## 3. Acceptance Criteria

- **AC-1 (shim).** A new test file `adapters/agent_shim.test.ts` (bun) covers `dropForeignVenv`:
  - foreign venv: removed from the env and `PATH`, with the stderr line;
  - venv inside the repo: kept;
  - `VIRTUAL_ENV` unset: env unchanged;
  - `git` failure: falls back to `cwd`, never throws.

  Export the function for the test the way `opencode_plugin.ts` exposes its testables. `agent_shim.ts` stays `<= 750` lines.
- **AC-2 (runner).** In `harness/tests/`, a test for `build_env` checks that a parent env with `VIRTUAL_ENV=/x/.venv` and `PATH=/x/.venv/bin:/usr/bin` yields an env without `VIRTUAL_ENV` and with `PATH=/usr/bin`, while other keys pass through.
- **Post-merge check (coordinator, not an AC).** After `mise run install`, the coordinator launches one Pi worker from a shell whose `VIRTUAL_ENV` points at another worktree's `.venv`. A `uv run pytest -q harness/tests/test_wilson.py` in that worker prints no `does not match the project environment path` warning. The result goes in §7.

## 4. Non-Goals

- No change to how venvs are created or activated; no `mise`/`direnv` config change.
- No pre-run validation of commands, `cwd` or binaries (the rest of AgentsView A2 is SPEC-H49's post-failure hint).

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-2 | `adapters/agent_shim.ts`, new `adapters/agent_shim.test.ts`, `harness/feature_ab/runner.py`, a test under `harness/tests/` | — |

**Owner-gated verify:** `adapters/agent_shim.ts` is in `SEATBELT_DEPENDENT_FILES` (`verify_rules.rs:29-40`). Every agent, the coordinator included, runs inside Seatbelt, so `hkit verify` fails closed (`HG-BRONZE-OS-NESTED-VERIFY`) and commits are refused. The worker leaves the change uncommitted, and the owner runs `hkit verify` and commits from an unwrapped shell.

## 6. Verification (fail-closed)

`bun test adapters/ && uv run pytest -q harness/tests && cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .`

## 7. Log

- 2026-12-08: Antigravity review (FAIL, 2 P0): Seatbelt nested verify (owner-gated); deleted-venv fail-open and macOS realpath asymmetry; utility-call noise and `HKIT_KEEP_VENV` opt-out; AC-3 moved out of `acs`; `pi_host.py` covered.
- 2026-12-08: drafted by the coordinator from the AgentsView breakdown (`msg_31517b75af3e`) and a read-only query of `sessions.db`.
- 2026-12-08: T02 — Bun.spawn ignored env deletions; pass env: process.env (post-merge check of 7c0efec).
- 2026-12-08: delivered. The owner verified and committed T01 (`ca407c2`, PASS 1390 tests) and T02 (`3c12bc1`, PASS 1154), both integrated (`7c0efec`, `d2422e2`). Installed `hkit 0.1.0 (d2422e2f4b98)`. Post-merge check with the installed `pi` shim and `VIRTUAL_ENV=/Users/shibuka/orca/agent-harness/.venv`: the child sees `VIRTUAL_ENV=unset` and `uv run` prints no `does not match` warning. Without the shim, the warning appears.
