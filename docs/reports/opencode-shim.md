# Report: opencode host-level trace shim — versioned + wired into `hkit install-user`

## Design Gate (≤ 10 lines)

1. Target: version the live `~/.opencode/bin/opencode` trace shim as `adapters/opencode_shim.sh`
   and wire it into `hkit install-user` (idempotent install, fail-closed install context,
   fail-open runtime).
2. Files: `adapters/opencode_shim.sh` (new, 30L); `crates/hkit-cli/src/opencode_shim.rs` (new
   module: install fn + tests — config.rs was at 596L vs the 650L cap); `config.rs` (+~10L:
   install call in `run_install_user`, test seeds); `main.rs` (+1L `mod`); this report.
3. Deepest module: `opencode_shim::install_opencode_shim(home)` — missing binary → err; foreign
   `opencode` with existing `opencode.real` → refuse; foreign `opencode` without `.real` →
   rename to `.real`; our shim (current or legacy marker) → refresh in place. Never clobbers `.real`.
4. Non-Goals: no shim uninstall/restore path, no doctor provenance check, no commit.

## What was versioned

`adapters/opencode_shim.sh` (30L sh, installed mode 0755) — the previously unversioned but
validated host-level fix from `docs/reports/run-wrap-opencode-adapter.md`. Four gates, all
fail-open, each exec'ing the real binary when it does not apply:

1. `HKIT_NO_WRAP=1` or hkit missing → exec real binary.
2. No `ORCA_AGENT_SESSION_ID` (plain CLI use) → exec real binary.
3. No `harness.yaml` within 12 levels upward (fail-open gate mirroring the plugin's
   `findHarnessRoot`) → exec real binary.
4. Otherwise → `exec hkit run wrap -- <real binary> "$@"`.

Parameterization (cheap): `HKIT_BIN` defaults to `$HOME/.local/bin/hkit` and
`HKIT_OPENCODE_REAL` defaults to `$HOME/.opencode/bin/opencode.real`, overridable for tests
and unusual layouts. The shim carries the marker `HKIT_OPENCODE_SHIM=1` so installs can
recognize our own file idempotently; the legacy unversioned shim's header line
(`Host-level trace wrapper (hkit fix)`) is also accepted, so machines already running the
unversioned shim (including this one) upgrade cleanly instead of hitting the refuse path.

## Install semantics

`hkit install-user` now calls `install_opencode_shim` after the Antigravity/hooks merge and
before the opencode/pi adapters + skills:

- **Idempotent:** rerunning writes/refreshes the shim and never touches `opencode.real`.
- **Adopts the real binary:** if `~/.opencode/bin/opencode` exists, is not our shim, and
  `opencode.real` does not exist, it is renamed to `opencode.real` (the live machine's state).
- **Refuse path (fail-closed):** if `opencode` is foreign *and* `opencode.real` already exists,
  install exits 1 with `[HG-INSTALL-USER] refusing: ...` — no clobbering of an existing real
  binary; both files are left untouched.
- **Missing binary (fail-closed):** neither `opencode` nor `opencode.real` exists → exit 1
  (`missing binary ... install opencode first`).
- **Runtime is fail-open by design:** the shim never blocks a session; without session id,
  hkit, or a harness root upstream, the real binary runs untouched. Install is fail-closed,
  runtime is fail-open — both are correct for their contexts.

Uninstall intentionally does not remove the shim (removing it would leave the real binary
renamed and PATH broken); this is a known, documented limitation.

## Gates

- `cargo fmt --all -- --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo test` — all pass (73 in hkit-cli incl. 2 new `opencode_shim` tests: rename/idempotence
  and fail-closed refuse/missing-binary; existing `config.rs` install tests updated to seed a
  fake opencode binary, since install now fails closed without one).

## Smoke evidence (sandboxed HOME, `HOME=$(mktemp -d)`, fake hkit + fake real binary)

1. **Session id + harness.yaml** (cwd two levels under a dir with `harness.yaml`) →
   `HKIT_WRAP run wrap -- <home>/.opencode/bin/opencode.real --foo`, exit 0 (wrapped).
2. **Session id, no harness.yaml upstream** (plain mktemp dir) → `REAL_EXEC --noharness`.
3. **No session id** (cwd under `harness.yaml`, `env -u ORCA_AGENT_SESSION_ID`) → `REAL_EXEC --baz`.
4. **Extra:** `HKIT_NO_WRAP=1` + session id + harness.yaml → `REAL_EXEC --qux`.
- **Idempotence:** `install-user` run twice, both exit 0; `opencode.real` byte-identical after
  run 2; shim carries the marker.
- **Refuse:** foreign `opencode` + pre-existing different `opencode.real` → exit 1, both files
  unchanged. **Missing binary:** empty home → exit 1.
- Test-harness note: scenario 3 initially appeared wrapped because this Orca agent session
  itself exports `ORCA_AGENT_SESSION_ID`; cleared with `env -u`, then correct.

## Known failure mode: macOS provenance re-seal (SIGKILL/137)

During testing, `hkit` itself was SIGKILLed (exit 137) because macOS Gatekeeper re-sealed
`com.apple.provenance` on the copied binary; the fix was a clean content copy
(`cat hkit > hkit.clean && mv hkit.clean hkit`). A doctor check ("hkit run fails with
signal/137 or codesign reports rejected → say so") was considered but not added to keep the
diff surgical and within the LOC caps; it is recorded here as a known failure mode with a
one-line remedy. Symptoms: freshly built/copied binary dies instantly with 137, no output;
remedy: re-copy by content, or `xattr -c hkit`, then rerun.

## Remaining host-level gap

The shim closes the plugin-load TRACEPARENT gap only on machines where Orca launches
`opencode` from PATH and `hkit install-user` has run. The no-shim alternative would be an
Orca app-level custom command pointing at `hkit run wrap -- opencode`, but that is GUI-only
and global per agent rather than per-repo gated by `harness.yaml`, so the PATH shim remains
the better host-level mechanism. Statuses: install fail-closed (verified), runtime fail-open
(verified), Bronze untouched, no secrets handled by the shim.

## Diff summary

- `adapters/opencode_shim.sh` (new, 30L) — versioned shim, marker + parameterized paths.
- `crates/hkit-cli/src/opencode_shim.rs` (new, 130L) — install fn + 2 tests.
- `crates/hkit-cli/src/config.rs` — install call + test seeds (606L, under the 650L cap).
- `crates/hkit-cli/src/main.rs` — `mod opencode_shim;`.

Not committed, per brief.
