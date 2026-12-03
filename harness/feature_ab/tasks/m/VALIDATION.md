# VALIDATION — SPEC-H39 T01-M (tier `m`)

Pinned commit: `d0bd20dea23b197e05f0130107d77282ebf7f126`. `T = harness/feature_ab/tasks/m`.
Fresh detached worktree created with `git worktree add --detach "$V" d0bd20dea23b197e05f0130107d77282ebf7f126`.
`echo CARGO_TARGET_DIR=$CARGO_TARGET_DIR` → `CARGO_TARGET_DIR=<unset>`.
`uv` CPython 3.13.18; ruff config: line-length 120, lint `E4,E7,E9,F,B`.

## BASE — hidden test against the untouched pinned commit

```
cp "$T/hidden_test_spread.py" "$V/harness/tests/hidden_test_spread.py"
(cd "$V" && uv run pytest -q harness/tests/hidden_test_spread.py)
```
Last lines:
```
E   ImportError: cannot import name 'spread_metrics' from 'harness.efficiency_eval' (.../val/harness/efficiency_eval.py)
ERROR harness/tests/hidden_test_spread.py
!!!!!!!!!!!!!!!!!!!! Interrupted: 1 error during collection !!!!!!!!!!!!!!!!!!!!
1 error in 0.51s
```
**BASE exit=2** (non-zero, as required).

## REF — apply reference.patch, rerun hidden test

```
git -C "$V" apply "$T/reference.patch" && echo applied
```
Output: `applied`. Patch contains only `harness/efficiency_eval.py`, new `harness/run_spread.py`, new `harness/tests/test_run_spread.py`; no `harness/feature_ab/` content.

```
(cd "$V" && uv run pytest -q harness/tests/hidden_test_spread.py)
```
Last lines:
```
......                                                                   [100%]
6 passed in 0.17s
```
**REF exit=0**.

## VERIFY — reference with hidden test removed, cold then warm

```
rm "$V/harness/tests/hidden_test_spread.py"
VERIFY='uv run ruff format --check harness/ && uv run ruff check harness/ && uv run pytest -q harness/tests/'
(cd "$V" && /usr/bin/time -p sh -c "$VERIFY")
```
Cold last lines:
```
32 files already formatted
All checks passed!
143 passed in 2.94s
real 3.47
user 3.07
sys 0.89
```
**VERIFY exit=0**; cold wall = **3.47 s**.

Warm rerun (same command):
```
32 files already formatted
All checks passed!
143 passed in 2.65s
real 2.92
user 2.32
sys 0.88
```
**VERIFY_WARM exit=0**; warm wall = **2.92 s**.

## HKIT — what the stop gate runs

```
(cd "$V" && /usr/bin/time -p hkit verify --diff --repo .)
```
Last lines:
```
PASS [blake3:c6cefbc60d92]
real 65.88
user 17.10
sys 12.32
```
**HKIT exit=0**.

## Margin

`timeout_s = 900`, cold scoped-verify wall = `3.47 s` → `margin = 900 / 3.47 = 259.37` (>= 2.0).

## Optional line-budget probe

In a separate fresh worktree, after applying the reference, 10 comment lines were appended to `harness/efficiency_eval.py` (744 → 758 lines, over the 750 cap) and `hkit verify --diff --ratchet --repo .` was run. Result: `PASS [blake3:c2bb7c7b4f02]`, exit 0, real 54.37 s — **no `HG-RATCHET-FILE-LINES` report**. Cause: `BUILTIN_SLOP_ROOTS` in `crates/hkit-cli/src/verify.rs:47` are `adapters, crates, data-ml/src, harness/scripts, src`, so `harness/*.py` is outside the slop-ratchet scan scope in this repo; the 750-line cap for `harness/**/*.py` is enforced here by the hidden test's glob check and AGENTS.md invariant 4, not by that rule. Recorded as a finding, not a task failure.

Cleanup: both temporary worktrees removed with `git worktree remove --force "$V"`.

## Re-pin da2041c (2026-12-01)

Pinned commit `da2041cf2c79aaf7daa48dad0158b92c9b177885`.

- BASE exit!=0 (hidden test, real 1.13s) — fails as required
- REF exit=0 (hidden test after `reference.patch`, real 0.37s)
- VERIFY exit=0 (scoped verify, real 3.38s)
- HKIT exit=0 (`hkit verify --diff --repo .`, real 54.75s); last line: `PASS [blake3:df6a920b7baf]`
- margin = 900 / max(3.38, 54.75) = 16.4 (>= 2.0)
`reference_wall_s` = VERIFY real = 3.38.

## Re-pin f26bb66 (2026-12-02)

Pinned commit `f26bb6618f220c65cc6441c354dfb35e97269ef6` (da2041c + the data-ml TUI flake fix only).

- BASE exit=2 (hidden test, real 1.02s) — non-zero as required
- REF exit=0 (hidden test after `reference.patch`)
- VERIFY exit=0 (scoped verify, real 3.42s)
- HKIT exit=0 (`hkit verify --diff --repo .`, real 54.94s); last line: `PASS [blake3:3e80b2f500a8]` (flake fixed)
- margin = 900 / max(3.42, 54.94) = 16.38 (>= 2.0)
`reference_wall_s` = VERIFY real = 3.42.
