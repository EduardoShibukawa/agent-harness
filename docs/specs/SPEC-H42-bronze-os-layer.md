---
type: Spec
id: SPEC-H42
title: OS-Level Read-Only Layer for Bronze Sources
description: "Four judge rounds on SPEC-H40 kept finding narrower shell spellings that the lexical HG-BRONZE-READONLY gate missed. Add an OS-enforced layer so a missed spelling cannot write Bronze: a spike maps what each host and macOS can enforce, then the hkit agent shims launch agents under a write-deny profile for the absolute Bronze roots, and host-native bash sandboxes (where they exist) deny writes to the other agents' stores. The lexical gate stays as the early, explaining layer."
rag_index: false
tags: [spec, bronze, safety, sandbox, seatbelt, defense-in-depth]
related:
  - docs/INDEX.md
  - docs/specs/SPEC-H40-bronze-precision.md
  - docs/specs/SPEC-H12-bronze-jail-for-medallion.md
  - crates/hkit-cli/src/agent_shim.rs
  - adapters/agent_shim.ts
  - harness.yaml
  - AGENTS.md
created: 2026-12-02T00:00:00Z
updated: 2026-12-02T00:00:00Z
horizon: V2
adrs: [ADR-H04]
status: draft
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H42 — OS-Level Read-Only Layer for Bronze Sources

> **Owner decision (2026-12-02):** after SPEC-H40 (PR #40), add an OS-enforced layer so Bronze no longer depends only on parsing shell text. **Baseline:** `main` @ `49b80b6`.

## 1. Context

**Why a second layer.** `HG-BRONZE-READONLY` decides from the command text. SPEC-H40 closed four bypass classes, but each review round found narrower ones: pipes into `xargs`, brace/subshell grouping, quotes inside `$()`, and `git` inside backticks. A shell has unbounded spellings, so a lexical gate cannot be complete. The Medallion ETL already relies on an OS jail for the same reason (SPEC-H12).

**Two kinds of Bronze, with different rules:**

| Kind | Paths (`harness.yaml` `protected_paths` + built-ins, `crates/hkit-core/src/lib.rs:58-59`) | Who may write |
|---|---|---|
| **Foreign repos** | `/Users/shibuka/Projetos/alti`, `/Users/shibuka/orca/workspaces/alti/grouper` | No agent process, ever |
| **Agent stores** | `~/.claude/projects`, `~/.gemini/antigravity-cli/brain`, `opencode.db`, `~/.pi/agent/sessions` | Each agent CLI writes its own store (transcripts, db). Its **tool subprocesses** (Bash, shell) must not write any store. |

So denying writes to the agent process tree as a whole would break the agents. The layer must deny the foreign repos to the whole tree, and deny the stores only to tool subprocesses.

**What exists to build on:**
- `hkit install-user` already puts shims in front of `claude`, `codex`, `pi`, `dsh` and `opencode` (`crates/hkit-cli/src/agent_shim.rs`, template `adapters/agent_shim.ts`). Every agent start already passes through hkit.
- macOS Seatbelt (`sandbox-exec` with an SBPL profile) can deny `file-write*` on subpaths for a process tree.
- Some hosts sandbox their own tool subprocesses (to verify per host in T01).

## 2. Acceptance Criteria

- **AC-1 (Spike: what can be enforced, per host).** `docs/reports/2026-12-xx-bronze-os-spike.md` answers, with a reproduced command for each answer, on this Mac:
  1. Does a Seatbelt profile (`sandbox-exec -p`) denying `file-write*` on the two foreign repos, applied by the shim, stop writes from the agent and all its children? What breaks: `git` operations elsewhere, tool startup, or keychain, network or TTY access?
  2. For each host (Claude Code, OpenCode, Antigravity, pi), is there a native, configurable sandbox or permission layer for tool subprocesses that can deny writes to the agent stores? Name the setting and its exact semantics.
  3. Seatbelt is deprecated: what is its status on this macOS, and what is the Linux equivalent (Landlock/bubblewrap) for portability?
  4. Can a profile allow the agent CLI to write its own store while denying its tool subprocesses? If not, which host-native layer covers that case?
- **AC-2 (Foreign repos: OS-enforced).** When the agent is started through an hkit shim, it runs under a generated Seatbelt profile that denies `file-write*` on every **absolute** entry of `protected_paths` plus the built-in foreign roots.
  - **Generation:** the profile is generated from `harness.yaml` at launch. Paths are canonicalized (symlinks resolved), and the profile also covers each root's real path.
  - **Opt-out:** only by an explicit `HKIT_OS_BRONZE=off` env, which is logged.
  - **Failure handling:** if `sandbox-exec` is missing or fails, the shim logs `HG-BRONZE-OS-UNAVAILABLE` and still starts the agent (the shims fail open, `agent_shim.rs:3`). The lexical gate remains active, and `hkit doctor` reports the layer as off.
  - **Tests:** from inside a shimmed agent, `rm`, `mv`, `touch`, `git commit` and redirects into the foreign repos fail with `Operation not permitted`. Reads and all writes elsewhere still work.
- **AC-3 (Agent stores: host-native where available).** For each host where T01 found a native tool-subprocess write restriction, `hkit install-user` writes the host config so tool subprocesses cannot write any agent store, while the host process keeps writing its own. Hosts without such a layer keep only the lexical gate, and `hkit doctor` reports them as `lexical-only`. No adapter grows past its `<= 50 LOC` budget. If one would, the config ships as a template file instead.
- **AC-4 (Defense in depth, measured).** Replay every SPEC-H40 frozen negative case, plus the four judge rounds' examples, through a shimmed agent session with the lexical gate **disabled** for the test only (a test-only env flag inside the test harness, never a `features:` toggle, since Bronze stays `safety`). Report how many the OS layer alone blocks:
  - foreign-repo cases: all must be blocked;
  - agent-store cases: per host, as AC-3 allows.

  Then re-enable the gate and confirm that no everyday command regresses: the H40 probe script's allow list plus normal `cargo`/`git`/`uv` work.

## 3. Non-Goals

- No removal or weakening of the lexical gate (it stays the early, explaining layer that gives the agent a hint).
- No OS layer for the Medallion ETL (SPEC-H12 already covers it).
- No root, MDM, kernel extension, or system-wide policy; per-process profiles only.
- No Linux implementation in this spec (the spike only records the path).

## 4. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1 | `docs/reports/2026-12-xx-bronze-os-spike.md`, throwaway probes under `.storage/` only | — |
| T02 | AC-2 | `adapters/agent_shim.ts` (profile launch), `crates/hkit-cli/src/agent_shim.rs` (profile generation, `<= 750L`), `crates/hkit-cli/src/doctor*.rs` (status line), tests | T01 + coordinator go/no-go on the T01 findings |
| T03 | AC-3 | per-host config templates under `adapters/`, `crates/hkit-cli/src/user_adapters.rs`, tests | T01 |
| T04 | AC-4 | `crates/hkit-cli/tests/bronze_os_layer.rs` (or a harness script), report section | T02, T03 |

T01 is a spike: its outcome may shrink T02/T03 (e.g. if Seatbelt breaks a host, T02 falls back to host-native layers only). The coordinator decides go/no-go per task from the T01 report, judged by Antigravity.

## 5. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`; `bun test adapters/`; the AC-4 replay; `hkit verify --diff --ratchet --layer all` PASS. Installing the new shims is done by the coordinator only, after the final judge.

## 6. Log

- 2026-12-02: drafted by the top coordinator after SPEC-H40's four judge rounds.
