# Validation — SPEC-H39 T02-Z (tier `z`)

All commands below were run exactly as specified, against a detached worktree at the pinned
commit `d0bd20dea23b197e05f0130107d77282ebf7f126`.

```
T=$PWD/harness/feature_ab/tasks/z; V=$(mktemp -d)/val
git worktree add --detach "$V" d0bd20dea23b197e05f0130107d77282ebf7f126
mkdir -p "$V/harness/tests" && cp "$T/hidden_test_trigger_rates.py" "$V/harness/tests/hidden_test_trigger_rates.py"
(cd "$V" && uv run pytest -q harness/tests/hidden_test_trigger_rates.py); echo "BASE exit=$?"
git -C "$V" apply "$T/reference.patch" && echo applied
(cd "$V" && uv run pytest -q harness/tests/hidden_test_trigger_rates.py); echo "REF exit=$?"
rm "$V/harness/tests/hidden_test_trigger_rates.py"
(cd "$V" && /usr/bin/time -p sh -c 'uv run ruff format --check harness/ && uv run ruff check harness/ && uv run pytest -q harness/tests/'); echo "VERIFY exit=$?"
(cd "$V" && /usr/bin/time -p sh -c 'uv run ruff format --check harness/ && uv run ruff check harness/ && uv run pytest -q harness/tests/')
(cd "$V" && /usr/bin/time -p hkit verify --diff --repo .); echo "HKIT exit=$?"
git worktree remove --force "$V"
```

`echo CARGO_TARGET_DIR=$CARGO_TARGET_DIR` → `CARGO_TARGET_DIR=` (unset; default target dir).

## Results

| Step | Exit | Last output lines |
|---|---|---|
| `WORKTREE_ADD` | 0 | `Preparing worktree (detached HEAD d0bd20d)` / `HEAD is now at d0bd20d docs(SPEC-H38,H39): apply Antigravity r2 (4 P0, 1 P1)` |
| BASE (hidden test on pinned commit) | **2** (non-zero, required) | `E   ImportError: cannot import name 'trigger_rates' from 'harness' (unknown location)` / `ERROR harness/tests/hidden_test_trigger_rates.py` / `1 error in 0.04s` |
| `git apply reference.patch` | 0 | `APPLY exit=0` |
| REF (hidden test after reference) | **0** | `........... [100%]` / `11 passed in 0.01s` |
| VERIFY cold | **0** | `32 files already formatted` / `All checks passed!` / `147 passed in 3.55s` / `real 4.08` `user 2.88` `sys 0.99` |
| VERIFY warm | 0 | `147 passed in 2.84s` / `real 3.11` `user 2.46` `sys 0.84` |
| HKIT (`hkit verify --diff --repo .`) | **0** | `PASS [blake3:a534464868b2]` / `real 53.58` `user 16.77` `sys 11.09` |
| `WORKTREE_REMOVE` | 0 | `WORKTREE_REMOVE exit=0` |

`reference_wall_s` = **4.08** (cold scoped-verify, `/usr/bin/time -p` real seconds from the fresh
worktree). `timeout_s` = 900. **margin = 900 / 4.08 = 220.6 >= 2.0.**

Note (unrelated to the reference): the very first `hkit verify --diff --repo .` in the working
branch, before the Rust cache was warm, exited 1 with `FAIL [blake3:d944d699e8ed]` (stale blake3
tree on a cold build); re-running produced `PASS [blake3:c518536973f9]` with exit 0, and the
stop-gate run inside the fresh validation worktree above exited 0 with `PASS`.
