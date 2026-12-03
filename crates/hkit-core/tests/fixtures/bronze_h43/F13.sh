cd /Users/shibuka/orca/workspaces/agent-harness/h39-orch/.storage/handoff/h39-briefs && cat > T05a.md <<'EOF'
---
spec: SPEC-H39
task: T05a
acs: [AC-4]
touch: ["harness/feature_ab/runner.py", "harness/tests/test_feature_ab.py"]
tests_frozen: ["harness/tests/test_feature_ab.py"]
done_when: "uv run ruff format --check harness/ && uv run ruff check harness/ && uv run pytest -q harness/tests/"
---
# SPEC-H39 T05a — runner arm `<group>-off`

Contract: `docs/tasks/SPEC-H39/T05a.md`. Do not read any spec; do not run the runner against a model; no `opencode` CLI; never `mise run install`/`hkit install-user`, `git stash`, `--no-verify`, amend, or push.

## Change (`harness/feature_ab/runner.py`, stays <= 500 lines formatted)
- `arm_modes(arm)` (`:45-47`) today returns `None` for `noharness` and `{g: arm for g in GROUPS}` otherwise (`GROUPS` = toggleable groups from the schema, `:30`). Add: an arm named `<group>-off` where `<group>` is in `GROUPS` returns every group `deny` except that group `off`. Any other arm name not in `deny`, `shadow`, `noharness` raises `ValueError` (so `safety-off`, `routing-off`, `bogus` are rejected).
- `main` (`:390-428`): validate every `--arms` entry with `arm_modes` before running anything; on `ValueError` print to stderr and return 2.
- Nothing else changes: `_flaky_check` stays deny-only, `with_hkit` stays `arm != "noharness"`.

## Tests (RED first, `harness/tests/test_feature_ab.py`; commit `test(SPEC-H39 T05a): RED` with only this file)
1. `arm_modes("completion_proof-off")` == all `GROUPS` `deny` except `completion_proof: off`; same shape for `anti_loop-off`.
2. `arm_modes("safety-off")`, `arm_modes("routing-off")`, `arm_modes("bogus")` raise `ValueError`.
3. `set_features_block(text, arm_modes("completion_proof-off"))` yields YAML whose `features` mapping has `completion_proof: off`.
4. `main(["--model", "m", "--arms", "deny,bogus"])` returns 2 and runs nothing (monkeypatch `ps_output` to "" and `run_one` to raise if called).
Then implement; commit `feat(SPEC-H39 T05a): <group>-off ablation arm`. Run `hkit verify --diff --repo .` before committing (the commit hook needs a fresh receipt). LAST action: `orca orchestration send --type worker_done` with both SHAs, test count and `wc -l` of the runner.
EOF
cat > T05b.md <<'EOF'
---
spec: SPEC-H39
task: T05b
acs: [AC-1, AC-4]
touch: ["harness/feature_ab/tasks/{s,m,c,z}/task.json", "harness/feature_ab/tasks/{s,m,c,z}/VALIDATION.md"]
tests_frozen: []
done_when: "each VALIDATION.md has a 'Re-pin f26bb66' section with BASE exit!=0, REF exit=0, VERIFY exit=0, HKIT exit=0, margin>=2.0"
---
# SPEC-H39 T05b — re-pin the 4 eval tasks to f26bb66 and re-validate

Contract: `docs/tasks/SPEC-H39/T05b.md`. Do not read any spec. Never edit `reference.patch`, `hidden_*`, `TASK.md` or `rubric.md`. No `opencode` CLI; never `mise run install`/`hkit install-user`, `git stash`, `--no-verify`, amend, or push.

New pin: `f26bb6618f220c65cc6441c354dfb35e97269ef6` (branch `EduardoShibukawa/h39-pin-flakefix`) = the old pin `da2041c` + only the data-ml TUI flake fix. In each `harness/feature_ab/tasks/<t>/task.json` set `"pinned_commit"` to that SHA. Then for each tier `<t>` in s, m, c, z (literal paths; `git worktree remove` needs a literal path):
```bash
T=$PWD/harness/feature_ab/tasks/<t>
git worktree add --detach /tmp/h39p-<t> f26bb6618f220c65cc6441c354dfb35e97269ef6
# copy the hidden test (src/dest from task.json "hidden_tests") into /tmp/h39p-<t>/<dest>
(cd /tmp/h39p-<t> && /usr/bin/time -p sh -c '<hidden_cmd>'); echo "BASE exit=$?"     # MUST be non-zero
git -C /tmp/h39p-<t> apply "$T/reference.patch" && echo applied
(cd /tmp/h39p-<t> && <hidden_cmd>); echo "REF exit=$?"                               # MUST be 0
rm /tmp/h39p-<t>/<dest>
(cd /tmp/h39p-<t> && /usr/bin/time -p sh -c '<scoped_verify joined with " && ">'); echo "VERIFY exit=$?"
(cd /tmp/h39p-<t> && /usr/bin/time -p hkit verify --diff --repo .); echo "HKIT exit=$?"   # MUST be 0 now (flake fixed)
git worktree remove --force /tmp/h39p-<t>
```
For `c`, set `reference_wall_s` = BASE real + VERIFY real (cold build); for s/m/z = VERIFY real. Append to each `VALIDATION.md` a section `## Re-pin f26bb66 (2026-12-02)` with the four exit codes, the `real` seconds, the HKIT last line and `margin = timeout_s / max(VERIFY real, HKIT real)` (must be >= 2.0). If BASE passes, REF fails, or HKIT fails, stop and `orca orchestration ask`.
Commit `chore(SPEC-H39 T05b): re-pin tasks to f26bb66 (flake-free)` after `hkit verify --diff --repo .` PASS. LAST action: `orca orchestration send --type worker_done` with the SHA and per tier BASE/REF/VERIFY/HKIT exit codes, seconds and margin.
EOF
cd /Users/shibuka/orca/workspaces/agent-harness/h39-orch && for n in h39-t05a h39-t05b; do orca worktree create --environment local --name $n --repo id:10cd717e-6e69-4ecb-bcc9-5b43fad80fce --base-branch EduardoShibukawa/h39-orch --parent-worktree current --setup skip --json >/dev/null 2>&1; git -C ../$n log --oneline -1; done