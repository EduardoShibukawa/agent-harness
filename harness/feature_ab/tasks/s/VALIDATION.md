# Validation — SPEC-H39 T01-S

Pinned commit: `d0bd20dea23b197e05f0130107d77282ebf7f126`
Task dir (`T`): `/Users/shibuka/orca/workspaces/agent-harness/h39-t01-s/harness/feature_ab/tasks/s`
Worktree (`V`): `/private/var/folders/j0/q2d96k952j51bw3dgdw5qf_00000gn/T/opencode/h39t01s-val`
`CARGO_TARGET_DIR=` (empty/unset)

Note: the protocol's `V=$(mktemp -d)/val` was replaced with a fixed literal temp path because
the repo hook rejects `git worktree remove` on a non-literal target. All protocol steps and
commands are otherwise unchanged; the worktree was removed with a literal-path
`git worktree remove --force`.

## Commands and evidence (exact order)

1. `git worktree add --detach "$V" d0bd20dea23b197e05f0130107d77282ebf7f126`
   - `Preparing worktree (detached HEAD d0bd20d)` / `HEAD is now at d0bd20d docs(SPEC-H38,H39): apply Antigravity r2 (4 P0, 1 P1)`
2. `mkdir -p "$V/harness/tests" && cp "$T/hidden_test_wilson.py" "$V/harness/tests/hidden_test_wilson.py"`
3. `(cd "$V" && uv run pytest -q harness/tests/hidden_test_wilson.py)` → **BASE exit=2** (non-zero; `ImportError: cannot import name 'wilson_interval' from 'harness.ab_test'`). Last lines:
   ```
   E   ImportError: cannot import name 'wilson_interval' from 'harness.ab_test'
   !!!!!!!!!!!!!!!!!!!! Interrupted: 1 error during collection !!!!!!!!!!!!!!!!!!!!
   1 error in 0.61s
   ```
4. `git -C "$V" apply "$T/reference.patch" && echo applied` → `applied`
5. `(cd "$V" && uv run pytest -q harness/tests/hidden_test_wilson.py)` → **REF exit=0**. Last lines:
   ```
   ...........                                                              [100%]
   11 passed in 0.06s
   ```
6. `rm "$V/harness/tests/hidden_test_wilson.py"`
7. Cold scoped verify — `(cd "$V" && /usr/bin/time -p sh -c 'uv run ruff format --check harness/ && uv run ruff check harness/ && uv run pytest -q harness/tests/')` → **VERIFY exit=0**. Last lines:
   ```
   31 files already formatted
   All checks passed!
   ........................................................................ [ 48%]
   ........................................................................ [ 96%]
   ......                                                                   [100%]
   150 passed in 5.12s
   real 5.80
   user 2.43
   sys 1.52
   ```
8. Warm scoped verify — same command → exit 0. Last lines:
   ```
   31 files already formatted
   All checks passed!
   ........................................................................ [ 48%]
   ........................................................................ [ 96%]
   ......                                                                   [100%]
   150 passed in 2.83s
   real 3.07
   user 2.56
   sys 0.90
   ```
9. Stop gate — `(cd "$V" && /usr/bin/time -p hkit verify --diff --repo .)` → **HKIT exit=0**. Last line:
   ```
   PASS [blake3:ce3cc692988a]
   ```
   (`real 63.56`)
10. `git worktree remove --force <literal path>` → removed.

## Summary

| Check | Result |
| --- | --- |
| BASE hidden test | exit 2 (fail) — required non-zero |
| REF hidden test | exit 0 (pass) |
| VERIFY (cold scoped verify) | exit 0 |
| WARM scoped verify | exit 0 |
| HKIT `verify --diff` | exit 0 — `PASS [blake3:ce3cc692988a]` |

- Cold wall (`reference_wall_s`): **5.80 s** (`real` from step 7)
- Warm wall: **3.07 s** (`real` from step 8)
- `timeout_s`: 600
- Margin = `timeout_s / cold_wall_s` = `600 / 5.80` = **103.45** (≥ 2.0 required)

Also verified locally before restoring the product files: hidden test is clean under
`uv run ruff format --check` and `uv run ruff check` (both exit 0), and the reference
product change passes the full scoped verify (`32 files already formatted`, `150 passed`).
`reference.patch` contains only `harness/ab_test.py` and the new `harness/tests/test_wilson.py`;
it contains no hidden test and nothing under `harness/feature_ab/`.

## Re-pin da2041c (2026-12-01)

Pinned commit `da2041cf2c79aaf7daa48dad0158b92c9b177885`.

- BASE exit!=0 (hidden test, real 0.32s) — fails as required
- REF exit=0 (hidden test after `reference.patch`, real 0.19s)
- VERIFY exit=0 (scoped verify, real 4.2s)
- HKIT exit=0 (`hkit verify --diff --repo .`, real 53.55s); last line: `PASS [blake3:b3edb2c1deae]`
- margin = 600 / max(4.2, 53.55) = 11.2 (>= 2.0)
`reference_wall_s` = VERIFY real = 4.2.

## Re-pin f26bb66 (2026-12-02)

Pinned commit `f26bb6618f220c65cc6441c354dfb35e97269ef6` (da2041c + the data-ml TUI flake fix only).

- BASE exit=2 (hidden test, real 1.10s) — non-zero as required
- REF exit=0 (hidden test after `reference.patch`)
- VERIFY exit=0 (scoped verify, real 4.03s)
- HKIT exit=0 (`hkit verify --diff --repo .`, real 57.00s); last line: `PASS [blake3:d1752712f22e]` (flake fixed)
- margin = 600 / max(4.03, 57.00) = 10.53 (>= 2.0)
`reference_wall_s` = VERIFY real = 4.03.
