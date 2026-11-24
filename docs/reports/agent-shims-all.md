# Report: generalized host-level trace shim for all PATH agents (claude, codex, pi, dsh, opencode)

## Design Gate (≤ 10 lines)

1. Target: replace the opencode-only shim pair (`adapters/opencode_shim.sh` +
   `crates/hkit-cli/src/opencode_shim.rs`) with ONE parameterized template
   (`adapters/agent_shim.sh`) and ONE data-driven install module
   (`crates/hkit-cli/src/agent_shim.rs`) covering opencode, claude, codex, pi, dsh.
2. Files: `adapters/agent_shim.sh` (new, 31L); `adapters/opencode_shim.sh` **deleted**;
   `opencode_shim.rs` **deleted** (true deletion, no zombie fallbacks); `agent_shim.rs`
   (new, ~250L incl. tests); `config.rs` (1L call swap); `main.rs` (1L mod rename).
3. Deepest module: `install_agent_shims_in(home, brew_dir)` — per agent: adopt/rename,
   idempotent refresh via markers, refuse foreign+`.real` (fail-closed), skip-if-absent
   (printed reason, never fails install).
4. Non-Goals: no doctor provenance check (see Limitations), no uninstall/restore path,
   no shim uninstall, no commit.

## Template decision

**Full migration** (not "sit alongside"): `opencode_shim.sh` is deleted and opencode is
just the first entry in the agent list. The shared template is byte-equivalent in
behavior to the old one; the only textual change is the parameterization —
`@AGENT_NAME@` and `@REAL_PATH@` are substituted at install time, and the marker
becomes `HKIT_AGENT_SHIM=<name>`. Runtime env overrides are preserved:
`HKIT_BIN` (hkit path) and `HKIT_AGENT_REAL` (real binary path, formerly
`HKIT_OPENCODE_REAL` — the shim was only reachable via the versioned installer, so no
compat shim is needed). The four fail-open runtime gates are unchanged:

1. `HKIT_NO_WRAP=1` or hkit missing → exec real binary.
2. No `ORCA_AGENT_SESSION_ID` → exec real binary.
3. No `harness.yaml` within 12 levels upward → exec real binary.
4. Otherwise → `exec hkit run wrap -- <real binary> "$@"`.

Idempotent refresh recognizes the new marker `HKIT_AGENT_SHIM=<name>` **and** the two
legacy opencode markers (`HKIT_OPENCODE_SHIM=1`, `Host-level trace wrapper (hkit fix)`),
so this machine's live opencode shim upgrades cleanly on the next `install-user`
instead of hitting the refuse path.

## Data-driven install module

`agent_shim.rs` holds one table — no per-agent copy-paste:

| agent | real binary dir | legacy markers |
|---|---|---|
| opencode | `$HOME/.opencode/bin` | 2 (versioned + unversioned old shim) |
| claude | `$HOME/.local/bin` | — |
| codex | `$HOME/.local/bin` | — |
| pi | homebrew bin dir (see below) | — |
| dsh | homebrew bin dir (see below) | — |

Brew dir resolution: env `HKIT_BREW_BIN_DIR` (custom prefixes, sandboxed smoke) →
`/opt/homebrew/bin` → `/usr/local/bin`. Antigravity prints
`agent antigravity: not shimmable (not on PATH; Orca launches internally)` once per
install.

Per-agent semantics (the opencode contract, generalized):

- **Adopt:** foreign `name` without `name.real` → renamed to `name.real`, shim written.
- **Idempotent:** our shim (current or legacy marker) → refreshed in place; `.real`
  untouched.
- **Refuse (fail-closed):** foreign `name` with existing `name.real` → `FAIL
  [HG-INSTALL-USER] refusing to shim ...`, files untouched; the refusal is collected
  and makes the whole `install-user` exit 1 **after** every other agent still installs.
- **Skip-if-absent (never fails):** neither `name` nor `name.real` exists →
  `agent <name>: skipped (missing binary ...)`, exit status unaffected. (This generalizes
  the old opencode-only "missing binary → exit 1": with five agents, one absent agent no
  longer blocks the others.)

## Per-agent before/after

| agent | before | after |
|---|---|---|
| opencode | shimmed (opencode-only template) | shimmed via shared template (legacy refresh path) |
| claude | regular file, no producer | **born traced** via `~/.local/bin/claude` shim |
| codex | regular file, status hook only | **born traced** via `~/.local/bin/codex` shim |
| pi | homebrew binary, consumer reads TRACEPARENT only after start | **born traced** via shim next to brew binary |
| dsh | partial (`dsh_wrapper.py` via `run start` only) | **born traced** via shim next to brew binary |
| antigravity | not shimmable | printed limitation (Orca launches it internally) |

## Brew-upgrade interaction (pi/dsh)

Wrapping `/opt/homebrew/bin/pi` renames brew's binary to `pi.real`. A `brew upgrade pi`
overwrites the **real** binary at `pi` (brew does not know about our file), leaving the
shim intact — after an upgrade, `pi` is our shim and `pi.real` is the fresh brew build,
which is exactly the desired behavior (trace production survives upgrades). `brew
uninstall` would delete only its own tracked files (`pi`, and `pi.real` is untracked and
orphaned); the shim then points at a missing `pi.real` and, per gate 1's `[ ! -x ]`
check semantics, execs it — a shell error, fail-open in spirit (never silently
mis-traced). A subsequent `hkit install-user` restores the pair by skipping
(`missing binary`). Documented as accepted; no per-agent opt-in flag was added.

## Gates

- `cargo fmt --all -- --check` — PASS
- `cargo clippy --workspace --all-targets -- -D warnings` — PASS
- `cargo test` — PASS (4 suites: 0/3/64/74 tests, 0 failures)

New tests in `agent_shim.rs` (4): rename/idempotence/never-clobbers across all 5 agents;
legacy opencode marker refresh; skip-if-absent never fails; refuse is fail-closed yet
does not block other agents.

## Smoke evidence (sandboxed HOME)

Sandbox: `HOME=$SB/home`, `HKIT_BREW_BIN_DIR=$SB/brew`, fake executables for
opencode/claude/codex/pi/dsh plus a fake `hkit`.

1. **Install:** exit 0; all five agents shimmed (`<name>` = template with
   `HKIT_AGENT_SHIM=<name>` + baked `<name>.real`, mode 0755; originals preserved as
   `.real`); antigravity limitation printed.
2. **Runtime gates on claude** (with `env -u ORCA_AGENT_SESSION_ID`; note: the invoking
   Orca session exports `ORCA_AGENT_SESSION_ID`, which set-wrap-pollutes naive shells):
   - `HKIT_NO_WRAP=1` → `FAKE_claude` (gate 1).
   - no session id → `FAKE_claude` (gate 2).
   - session id, cwd without `harness.yaml` within 12 levels → `FAKE_claude` (gate 3).
   - session id, cwd 3 levels under `harness.yaml` → `FAKE_HKIT run wrap -- ...claude.real`
     (gate 4).
3. **Idempotence:** re-install exit 0; `claude.real` md5 unchanged.
4. **Refuse isolation:** foreign `claude` + existing `claude.real` → `refusing to shim
   claude ...`, foreign file and `.real` untouched, codex still shimmed, overall exit 1.
5. **Skip-if-absent:** `dsh` removed → `agent dsh: skipped (missing binary ...)`,
   other agents intact; exit reflects only the outstanding claude refusal.

## Limitations

- **Antigravity:** not on PATH (Orca launches it internally) — not shimmable at the
  host level; the existing `antigravity_hooks.json` remains its adapter. Printed once
  per install.
- **Doctor check (optional step):** not implemented — a provenance listing fits neither
  a few lines nor the current `doctor` shape; the `install-user` output itself now
  lists shimmed/skipped/unsimmable agents per run, which covers the observable need.
- `HKIT_AGENT_REAL` replaced `HKIT_OPENCODE_REAL`; nothing in-repo referenced the old
  variable outside the deleted shim.
- Not committed, per brief.
