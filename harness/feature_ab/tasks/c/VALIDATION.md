# Validation — SPEC-H39 T02-C (tier `c`)

Pinned commit: `d0bd20dea23b197e05f0130107d77282ebf7f126`
`echo CARGO_TARGET_DIR=$CARGO_TARGET_DIR` -> `CARGO_TARGET_DIR=` (unset; cargo 1.100.0)
Task dir: `harness/feature_ab/tasks/c` (referred to as `$T` below).
Worktree: `V=$(mktemp -d)/val`, created with `git worktree add --detach "$V" <pinned>` (exit 0).
Hidden test copied to `$V/crates/hkit-core/tests/hidden_py_complexity.rs`.

## Commands and results

```bash
(cd "$V" && cargo test -p hkit-core --test hidden_py_complexity); echo "BASE exit=$?"
# test result: FAILED. 1 passed; 5 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
# error: test failed, to rerun pass `-p hkit-core --test hidden_py_complexity`
# BASE exit=101
```
Base is non-zero as required: cases 1–5 fail (the 1 passing test is the case-6 regression group).

```bash
git -C "$V" apply "$T/reference.patch"; echo "APPLY exit=$?"
# APPLY exit=0
```

```bash
(cd "$V" && cargo test -p hkit-core --test hidden_py_complexity); echo "REF exit=$?"
# test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
# REF exit=0
```

Hidden test removed with `rm "$V/crates/hkit-core/tests/hidden_py_complexity.rs"` before scoped verify,
so the reference is verified as the agent would leave it.

Cold scoped verify (first run in the fresh worktree):
```bash
(cd "$V" && /usr/bin/time -p sh -c \
  'cargo fmt --all -- --check && cargo clippy -p hkit-core --all-targets -- -D warnings && cargo test -p hkit-core')
echo "VERIFY_COLD exit=$?"
# test result: ok. 190 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
#    Doc-tests hkit_core
# running 0 tests
# test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
# real 7.87
# user 13.13
# sys 1.68
# VERIFY_COLD exit=0
```
Cold wall = **7.87 s** (this is `reference_wall_s`).

Warm scoped verify (same command, second run):
```bash
(cd "$V" && /usr/bin/time -p sh -c \
  'cargo fmt --all -- --check && cargo clippy -p hkit-core --all-targets -- -D warnings && cargo test -p hkit-core')
echo "VERIFY_WARM exit=$?"
# test result: ok. 190 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
# real 0.89
# user 0.62
# sys 0.17
# VERIFY_WARM exit=0
```

Stop-gate equivalent:
```bash
(cd "$V" && /usr/bin/time -p hkit verify --diff --repo .); echo "HKIT exit=$?"
# PASS [blake3:d7ff62f9448b]
# real 30.54
# HKIT exit=0
```

Cleanup: `git worktree remove --force "$V"` -> exit 0.

## Summary

| Check | Result |
| --- | --- |
| BASE exit | 101 (non-zero, 5/6 hidden tests fail) |
| REF exit | 0 (6/6 pass) |
| VERIFY (cold) exit | 0 — 7.87 s |
| VERIFY (warm) exit | 0 — 0.89 s |
| HKIT exit | 0 — `PASS [blake3:d7ff62f9448b]`, 30.54 s |
| `timeout_s` | 1200 |
| margin = timeout_s / cold_wall_s | 1200 / 7.87 = **152.48** (>= 2.0) |

## Re-pin da2041c (2026-12-01)

Pinned commit `da2041cf2c79aaf7daa48dad0158b92c9b177885`.

- BASE exit!=0 (hidden test, real 6.35s) — fails as required
- REF exit=0 (hidden test after `reference.patch`, real 1.45s)
- VERIFY exit=0 (scoped verify, real 8.17s)
- HKIT exit=0 (`hkit verify --diff --repo .`, real 31.3s); last line: `PASS [blake3:d7bc8273eaf6]`
- margin = 1200 / max(8.17, 31.3) = 38.3 (>= 2.0)
Cold-build figure: `reference_wall_s` = BASE real 6.35 + VERIFY real 8.17 = 14.52.

## Re-pin f26bb66 (2026-12-02)

Pinned commit `f26bb6618f220c65cc6441c354dfb35e97269ef6` (da2041c + the data-ml TUI flake fix only).

- BASE exit=101 (hidden test, real 9.69s; 1 passed, 5 failed) — non-zero as required
- REF exit=0 (hidden test after `reference.patch`, 6/6 pass)
- VERIFY exit=0 (scoped verify, real 7.83s)
- HKIT exit=0 (`hkit verify --diff --repo .`, real 30.79s); last line: `PASS [blake3:2ff45deffce9]` (flake fixed)
- margin = 1200 / max(7.83, 30.79) = 38.97 (>= 2.0)
Cold-build figure: `reference_wall_s` = BASE real 9.69 + VERIFY real 7.83 = 17.52.
