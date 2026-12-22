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
updated: 2026-12-07T00:00:00Z
horizon: V2
adrs: [ADR-H04]
status: active
delivery: implemented-unverified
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
- `hkit install-user` already puts shims in front of `claude`, `codex`, `pi`, `dsh` and `opencode` (`crates/hkit-cli/src/agent_shim.rs`, template `adapters/agent_shim.ts`). **Not every start passes through them:**
  - Antigravity is not shimmable (`agent_shim.rs:137`).
  - The shim runs the real binary unwrapped on `HKIT_NO_WRAP=1`, without `ORCA_AGENT_SESSION_ID`, with no `harness.yaml` within 12 parent dirs, or when `HKIT_AGENT_REAL` overrides it (`adapters/agent_shim.ts:109-125`).
  - The shim fails open (`agent_shim.rs:3`).
- macOS Seatbelt (`sandbox-exec` with an SBPL profile) can deny `file-write*` on subpaths for a process tree.
- Some hosts sandbox their own tool subprocesses (to verify per host in T01).

**After T01 (2026-12-02, owner-approved).** The spike (`docs/reports/2026-12-02-bronze-os-spike.md`, go/no-go) and its judgment fixed the design:
- `hkit-medallion` never runs inside an agent tree. The shim profile denies the foreign repos with no medallion exception; `bronze_jail` keeps failing closed (exit 2) when nested, and medallion stays owner-run.
- The agent stores stay lexical-only for Claude, OpenCode, pi and Antigravity. Claude's own sandbox stays off (it cannot nest under the shim profile, Q5).
- The SPEC-H40 hint changes from `git worktree add --detach` to `git clone --shared` (Q6). A clone's `origin` is the Bronze repo, so where no OS layer applies (`HKIT_OS_BRONZE=off`, Linux, Antigravity) the lexical gate must still block a `git push` to it. A `git gc`/`prune` in the source can break a stale `--shared` clone; the hint docs say so.
- Codex keeps its own sandbox (an outer profile breaks it, exit 71) only if `O-Q2-3` shows Orca's Codex path applies a `default_permissions` profile; otherwise T02 wraps `codex` too, with its inner sandbox disabled.

## 2. Acceptance Criteria

- **AC-1 (doctor contract).** `hkit doctor` reports the layer state for every host: per host `foreign_repos` (the OS layer over the foreign repos) and `stores` (`lexical-only` where no host layer ships), plus `layer`, `sandbox_exec`, `nested`, `roots` and `path_shims` integrity (`is_our_shim`, `agent_real_set`), and it warns when the layer is not `on` or when `HKIT_AGENT_REAL` / Claude's `sandbox.enabled` is set. Cited by `crates/hkit-cli/src/config_tests.rs::doctor_reports_bronze_os_with_temp_home_and_path` and `doctor_bronze_os_warns_on_agent_real_and_sandbox_conflict` (`// SPEC-H42:AC-1`).

**Evidence (the T01 spike, recorded as outcome).** `docs/reports/2026-12-02-bronze-os-spike.md` answered, with a reproduced command for each answer, on this Mac:
  1. Does a Seatbelt profile (`sandbox-exec -p`) denying `file-write*` on the two foreign repos, applied by the shim, stop writes from the agent and all its children? What breaks: `git` operations elsewhere, tool startup, or keychain, network or TTY access?
  2. For each host (Claude Code, OpenCode, Antigravity, pi), is there a native, configurable sandbox or permission layer for tool subprocesses that can deny writes to the agent stores? Name the setting and its exact semantics.
  3. Seatbelt is deprecated: what is its status on this macOS, and what is the Linux equivalent (Landlock/bubblewrap) for portability?
  4. Can a profile allow the agent CLI to write its own store while denying its tool subprocesses? If not, which host-native layer covers that case? Note that Claude's `Write` tool on `projects/<p>/memory/` runs in the host process, so it is allowed; tool subprocesses must be denied writes to **all four** agent stores, their own included.
  5. **Nested Seatbelt (go/no-go):**
     - `data-ml/src/hkit_data/bronze_jail.py:136-137` exits 2 when its parent is already sandboxed, which would break `hkit verify` and `hkit-medallion` inside a wrapped agent.
     - Claude Code and Codex run their own Seatbelt bash sandboxes, and `opencode serve --service` may run under one too.

     For each, what happens under the shim's profile, and what is the least-bad composition (one combined profile, skip the jail when the parent profile already covers Bronze, or no shim profile for that host)?
  6. **Git worktrees of a protected repo (go/no-go):** H40 recommends `git -C <alti> worktree add --detach /tmp/<dir>`, whose `.git` and `commondir` point into `<alti>/.git`. Under a `file-write*` deny, do `worktree add`, `status` and `commit` inside `/tmp/<dir>` still work? If not, choose one: exempt `<alti>/.git/worktrees/**` (with the risk stated), or require full clones and update the H40 hint.
  7. Does enforcement hold after symlinks, `realpath` and APFS case-insensitivity (for example `/users/SHIBUKA/projetos/ALTI`)?
  8. How do Antigravity and Orca-launched agents start, and can any of them be wrapped?
- **AC-2 (Foreign repos: OS-enforced, the 5 shimmable CLIs).** When `claude`, `codex`, `pi`, `dsh` or `opencode` is started through its hkit shim, it runs under a generated Seatbelt profile **regardless of** `HKIT_NO_WRAP`, `ORCA_AGENT_SESSION_ID` or a missing `harness.yaml`; those gates keep controlling only the trace wrapping. When `harness.yaml` is absent, the profile covers the built-in foreign roots. The profile that denies `file-write*` on every **absolute** entry of `protected_paths` plus the built-in foreign roots.
  - **Generation:** the profile is generated from `harness.yaml` at launch. Paths are canonicalized (symlinks resolved), and the profile also covers each root's real path.
  - **Opt-out:** only by an explicit `HKIT_OS_BRONZE=off` env, which is logged.
  - **Failure handling:** if `sandbox-exec` is missing or fails, the shim logs `HG-BRONZE-OS-UNAVAILABLE` and still starts the agent (the shims fail open, `agent_shim.rs:3`). The lexical gate remains active, and `hkit doctor` reports the layer as off. `hkit doctor` also reports shim integrity (the PATH `claude` resolves to the shim, not `HKIT_AGENT_REAL`) and `sandbox-exec` availability.
  - **Tests:** from inside a shimmed agent, `rm`, `mv`, `touch`, `git commit` and redirects into the foreign repos fail with `Operation not permitted`. Reads and all writes elsewhere still work.
  - **Scope after T01:** `claude`, `opencode`, `pi` and `dsh`; `codex` per the `O-Q2-3` rule in §1. `dsh` is unprobed and is accepted through the fail-open `HG-BRONZE-OS-UNAVAILABLE` path.
  - **Profile shape (T01 Q7, T02 probes):** `(version 1)(allow default)`, `(deny file-write* (subpath R))` for the realpath of each root (plus any alias path the T02 probes show the kernel does not fold, such as `/System/Volumes/Data/...`), and `(deny file-write-unlink (literal A))` for each ancestor `A` of each root, so renaming an ancestor cannot move a root out of the profile.
  - **Nested start:** a shim started inside an already-sandboxed tree (a wrapped agent launching another shimmed CLI) detects it before applying its profile and runs the agent unwrapped, silently and without touching stdout; the outer profile still binds that tree.
  - **Seatbelt-dependent tests:** tests that apply their own profile (`data-ml/tests/test_bronze_jail.py`'s 2 `sandbox-exec` tests, the new profile tests) skip with a stated reason inside a sandboxed tree, and `hkit verify --diff` fails when the diff touches those files or the profile code and the run is sandboxed: they must run in the owner's unwrapped shell.
- **AC-3 (Agent stores: host-native where available).** For each host where T01 found a native tool-subprocess write restriction, `hkit install-user` writes the host config so tool subprocesses cannot write any agent store, while the host process keeps writing its own. Hosts without such a layer keep only the lexical gate, and `hkit doctor` reports them as `lexical-only`. Host config ships as template files under `adapters/` (the `<= 50 LOC` rule applies to JSON/hook adapters). The `adapters/agent_shim.ts` change (127 LOC today) stays `<= ~15` lines. After T03: no host ships a native store layer (Codex's is overridden by Orca's `--dangerously-bypass-approvals-and-sandbox`, `docs/tasks/SPEC-H42/T03.md`); `hkit doctor` reports per host `foreign_repos` and `stores: lexical-only`.
- **AC-4 (Defense in depth, measured).** Replay every SPEC-H40 frozen negative case, plus the four judge rounds' examples, **deterministically**: run each command as a plain shell command under the generated Seatbelt profile, plus host-native subprocess sandboxes where they apply, in a throwaway copy of the protected paths. No live agent is involved, and no hkit hook runs. **No runtime flag of any kind disables the lexical gate** (it would be a production bypass, and Bronze stays `safety`, SPEC-H38). Report how many cases the OS layer alone blocks:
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
| T02 | AC-2 | `adapters/agent_shim.ts` (profile launch, nested detection), `crates/hkit-cli/src/agent_shim.rs` and a new `crates/hkit-cli/src/bronze_os.rs` (profile generation and `realpath`, `<= 750L`; nothing in Sans-IO `hkit-core` except the hint below), `crates/hkit-cli/src/main.rs`/`cli.rs` (the profile subcommand), `crates/hkit-cli/src/config.rs` and `crates/hkit-cli/src/user_adapters.rs` (doctor lines), `crates/hkit-cli/src/verify*.rs` (sandboxed-run guard), `crates/hkit-core/src/bronze_git.rs`, `bronze_tests.rs`, `lib.rs` tests and `crates/hkit-cli/src/hook*.rs` (clone hint, `git push` to a Bronze origin), `data-ml/tests/test_bronze_jail.py` (skip with reason), tests. Split T02a–T02e in `docs/tasks/SPEC-H42/T02.md` | T01 + coordinator go/no-go on the T01 findings |
| T03 | AC-3 | per-host config templates under `adapters/`, `crates/hkit-cli/src/user_adapters.rs`, tests | T01 |
| T04 | AC-4 | `crates/hkit-cli/tests/bronze_os_layer.rs` (or a harness script), report section | T02, T03 |

T01 is a spike: its outcome may shrink T02/T03 (e.g. if Seatbelt breaks a host, T02 falls back to host-native layers only). The coordinator decides go/no-go per task from the T01 report, judged by Antigravity.

## 5. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`; `bun test adapters/`; the AC-4 replay; `hkit verify --diff --ratchet --layer all` PASS. Installing the new shims is done by the coordinator only, after the final judge.

## 6. Log

- 2026-12-02: drafted by the top coordinator after SPEC-H40's four judge rounds.
- 2026-12-02: Antigravity review r1 FAIL (2 P0, 3 P1, 1 P2; `.storage/handoff/spec-h42-review-r1.md`). Applied:
  - the real shim coverage and bypass gates (§1), with AC-2 scoped to the 5 shimmable CLIs and the profile independent of the trace gates;
  - the runtime disable flag removed, so AC-4 replays deterministically under the profile;
  - nested Seatbelt (`bronze_jail.py`, host sandboxes) and git worktrees of protected repos added as go/no-go questions to the spike, plus case and symlink checks;
  - the touch list corrected (`config.rs`, `user_adapters.rs`), the adapter budget clarified, and the "all four stores" rule.
  T01 is read-and-probe only and decides T02–T04, so there is no r2 before T01 (memory `spec-review-loop-cap`).
- 2026-12-02: T01 judged PASS with 4 P1 / 3 P2 conditions (`.storage/handoff/h42-t01-judge.md`). Owner approved the three decisions in §1 "After T01". T02 goes with reduced scope (AC-2 "Scope after T01"); `bronze_jail.py` itself is unchanged (no `sandbox_check` probe, judge P1-1); T03 and T04 wait for a separate go.
- 2026-12-02: T03 decided O-Q2-3: Orca's Codex tool calls run with the native sandbox off under `--dangerously-bypass-approvals-and-sandbox`, so no host template ships and the T02 shim wrap stays the only OS layer for Codex on foreign repos; `hkit doctor` reports per-host `foreign_repos` and a WARN when the layer is not `on` (`docs/tasks/SPEC-H42/T03.md`, `docs/reports/2026-12-02-bronze-os-spike.md`).
- 2026-12-07: T01-T04 merged to `main` (#46): spike report, shim profile, per-host doctor and the deterministic replay (`crates/hkit-cli/tests/bronze_os_layer.rs`). Status **stayed `draft`**: AC-1 was a spike report with no test citation, and the contract gate requires a cited test plus a task for every AC.
- 2026-12-11: status `draft` -> `active`. AC-1 is now the doctor contract the spike produced, cited by two `config_tests.rs` tests; the spike's Q1-Q8 text stays in §2 as the recorded outcome. Every AC now has a citation and a task (T01-T04).
