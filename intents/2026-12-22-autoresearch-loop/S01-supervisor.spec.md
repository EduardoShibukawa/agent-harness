---
kind: spec
id: AH-I011-S01
intent: AH-I011
milestone: R0
title: "Autoresearch supervisor: contract, scope check, time budget, paired keep-or-revert, ledger"
state: approved
priority: 3
depends_on: []
needs_mac: false
draft: S01-supervisor.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:37:00Z
  spec_hash: a578790e9bba38f1ba9fab0bd56335eb1fcf237b419322189442741c8bc90410
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge" (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: a578790e9bba38f1ba9fab0bd56335eb1fcf237b419322189442741c8bc90410
  at: 2026-12-23T01:35:13Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51219399678
pr: null
updated: 2026-12-23
---

# AH-I011-S01 — Autoresearch supervisor, proven in the cloud

## Why

Covers the first two done criteria of AH-I011: a contract that fails closed, and a supervisor
that gives the right verdict for a gain, a neutral edit, an out-of-scope edit, a hang and a gate
failure, the same on repeated runs. No model and no GPU are involved: candidates come from a
fixed list of patches, so every later milestone (LH-I003-S02 on the Mac, AH-I011-S02 with the
local model) reuses a loop whose decisions are already tested. Where the code lives follows the
owner's answer to AH-I011 Q1: the decision core in `hkit-core`, a thin command in `hkit-cli`.

## Scope

In:

1. **Contract.** `program.md` is YAML front matter plus a prose body. Fields: `target_file`
   (one repo-relative path), `frozen` (list of globs; the contract itself is always frozen),
   `gate_cmds` (list of shell commands), `bench_cmd` (shell command run inside a tree, printing
   one JSON object on its last stdout line), `metric` (`name`, `path` in that JSON,
   `direction: maximize | minimize`), `reps` (1 to 9), `min_gain` (fraction, at least 0.0),
   `iteration_budget_s`, `job_budget_s`, `max_iterations`. Unknown keys, a missing field, a
   `target_file` matched by `frozen`, or out-of-range numbers are errors.
   `schemas/autoresearch_program.schema.json` (Draft 2020-12) documents the same shape.
2. **Core (`hkit-core`, Sans-IO).** Pure functions: contract parse and validation; scope
   verdict from the changed paths, untracked paths and the frozen-file hashes before and after;
   the decision from paired samples (best and candidate, one pair per rep); one ledger row.
   Decision rule: `KEEP` when the median of the per-pair gains is at least `min_gain` **and**
   the candidate wins every pair; otherwise `REVERT` with the reason. Gain is
   `cand/best - 1` for `maximize` and `best/cand - 1` for `minimize`.
3. **Command (`hkit-cli`).** `hkit autoresearch check <program.md>` validates and prints the
   contract hash; exit 2 when invalid. `hkit autoresearch run <program.md> --repo <dir>
   --candidates <dir> --out <dir>` works in a disposable copy of `<dir>` (a git worktree or a
   copied tree with its own `git init`), and for each `*.patch` in `--candidates`, in name
   order, up to `max_iterations` and within `job_budget_s`:
   applies the patch; checks scope; runs `gate_cmds`; runs `bench_cmd` alternately in the best
   tree and the candidate tree (`B,C` then `C,B`), `reps` pairs; decides; on `KEEP` commits in
   the run's tree, on anything else resets to the best. Each child runs in its own process
   group; past `iteration_budget_s` the group is killed and the row is `TIMEOUT`. A candidate
   that does not apply is `CRASH`.
4. **Outputs** in `--out`: `results.tsv` (columns: `iter`, `started_at`, `candidate`,
   `verdict`, `reason`, `best_median`, `cand_median`, `median_gain`, `pairs_won`, `seconds`),
   `kept/` with one `git format-patch` file per kept commit, and one stdout line
   `AH_AUTORESEARCH_RESULT {json}` (contract hash, iterations, verdict counts, final best
   median). The contract hash is checked again before every iteration; a change stops the run
   with exit 2.
5. **Fixture** `tests/fixtures/autoresearch/`: a tiny repo whose `target.txt` holds numbers a
   shell `bench.sh` turns into a deterministic metric, a `gate.sh` that fails when
   `target.txt` says `correct=no`, a valid `program.md`, two invalid contracts, and five
   candidates: `01-gain` (+10%), `02-neutral` (+1%, under a `min_gain` of 0.02), `03-scope`
   (edits `gate.sh`), `04-hang` (makes `bench.sh` start a sleep whose command line holds
   `autoresearch-fixture-hang`, past the budget), `05-broken` (`correct=no`). When the variable
   `AR_FIXTURE_TAMPER` names a file, `bench.sh` appends a line to it on its first call; the
   test hook lives in the fixture only, never in the supervisor.

Out:

- Any model or proposer other than the patch list: AH-I011-S02.
- The Mac job, GPU lock, machine checks and two-binary builds: LH-I003-S02 (it calls this
  command).
- Pushing branches or opening PRs: the runner holds no token; a cloud session does that
  (AH-I011, "The loop", step 6).
- Statistical tests beyond the median-and-every-pair rule; `min_gain` values come from
  LH-I003-S01.

## Done when

- [ ] **AC-1** `hkit autoresearch check` accepts the fixture contract (exit 0, prints a
      64-hex hash) and rejects both invalid contracts (unknown key; `target_file` inside
      `frozen`) with exit 2.
- [ ] **AC-2** A run of the fixture over the five candidates writes five ledger rows with
      verdicts `KEEP`, `REVERT`, `SCOPE`, `TIMEOUT`, `REVERT` in that order, and the reasons
      name `min_gain`, the edited frozen path, the budget and the failing gate.
- [ ] **AC-3** The `TIMEOUT` row's `seconds` is at most `iteration_budget_s + 10`, and no
      process from that iteration is left running after the run ends.
- [ ] **AC-4** `kept/` holds exactly one patch, it touches only `target.txt`, and the final
      tree of the run differs from the fixture only by that patch.
- [ ] **AC-5** Three runs in a row give the same verdict column.
- [ ] **AC-6** A contract edited after the run started stops the run with exit 2 before the
      next iteration.
- [ ] **AC-7** Unit tests in `hkit-core` cover the decision rule (a median gain over
      `min_gain` with one lost pair is `REVERT`; `minimize` inverts the ratio) and the scope
      verdict (untracked file is `SCOPE`).
- [ ] **AC-8** The schema accepts the fixture contract's front matter and rejects the two
      invalid ones.
- [ ] **BC-1** Boundary check: AC-1 to AC-6 run the real `hkit` binary built from this tree as
      separate processes against a copy of the fixture, not library calls.

## Verifier

Run from the repo root in bash. Every command must exit 0.

```sh
cargo build -q -p hkit-cli || exit 1
H=./target/debug/hkit
F=tests/fixtures/autoresearch
# AC-1 BC-1
$H autoresearch check $F/repo/program.md | grep -Eq '^[0-9a-f]{64}$' || exit 1
$H autoresearch check $F/bad-unknown-key.md; test $? -eq 2 || exit 1
$H autoresearch check $F/bad-target-frozen.md; test $? -eq 2 || exit 1
# AC-2 AC-3 AC-4 AC-5 BC-1
for i in 1 2 3; do
  rm -rf /tmp/ar$i && $H autoresearch run $F/repo/program.md --repo $F/repo --candidates $F/candidates --out /tmp/ar$i || exit 1
  cut -f4 /tmp/ar$i/results.tsv | tail -n +2 | tr '\n' ' ' > /tmp/ar$i.v
  test "$(cat /tmp/ar$i.v)" = "KEEP REVERT SCOPE TIMEOUT REVERT " || exit 1
done
cmp /tmp/ar1.v /tmp/ar2.v && cmp /tmp/ar2.v /tmp/ar3.v || exit 1
awk -F'\t' '$4=="TIMEOUT" && $10 > 40 {exit 1}' /tmp/ar1/results.tsv || exit 1
! pgrep -f 'autoresearch-fixture-hang' || exit 1
test "$(ls /tmp/ar1/kept | wc -l)" -eq 1 || exit 1
grep -E '^diff --git' /tmp/ar1/kept/*.patch | grep -v ' a/target.txt ' && exit 1
grep -q 'AH_AUTORESEARCH_RESULT' /tmp/ar1/stdout.log || exit 1
# AC-6 BC-1
rm -rf /tmp/ar6 /tmp/ar6repo && cp -r $F/repo /tmp/ar6repo || exit 1
AR_FIXTURE_TAMPER=/tmp/ar6repo/program.md $H autoresearch run /tmp/ar6repo/program.md --repo /tmp/ar6repo --candidates $F/candidates --out /tmp/ar6; test $? -eq 2 || exit 1
# AC-7
cargo test -q -p hkit-core autoresearch || exit 1
# AC-8
cd data-ml && uv run pytest -q tests/test_autoresearch_program_schema.py || exit 1
```

The fixture contract sets `iteration_budget_s: 30`, so the AC-3 limit above is 40 seconds.
`run` copies its own stdout to `<out>/stdout.log`.

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above | cloud | every command exits 0 |
| Rust | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q` | cloud | exit 0 |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 3.

- Q1 of AH-I011 is answered (Rust core plus thin command), so nothing blocks this SPEC.
- LH-I003-S02 depends on this SPEC; LH-I003-S01 does not.
- No open PR touches `hkit-core` or `hkit-cli` modules named `autoresearch`.

## Size and risk

- Risk class: **medium** (new command that runs shell commands from a contract; the commands
  come from a file in the repo the owner controls, never from a model in this SPEC).
- 4 slices, the largest about 280 diff lines. Both new Rust files stay under 750 formatted lines.

Touch files:

- `crates/hkit-core/src/autoresearch.rs`
- `crates/hkit-core/src/lib.rs`
- `crates/hkit-cli/src/autoresearch.rs`
- `crates/hkit-cli/src/main.rs`
- `schemas/autoresearch_program.schema.json`
- `data-ml/tests/test_autoresearch_program_schema.py`
- `tests/fixtures/autoresearch/` (new: `repo/`, `candidates/`, two invalid contracts)

## Risks and rollback

| Risk | What limits it |
|---|---|
| A contract command touches files outside the run's tree | the run works in a disposable copy; the command runs with that copy as its working directory; the Mac job adds the lock and machine checks (LH-I003-S02) |
| A killed iteration leaves processes behind | each child gets its own process group, killed as a group; AC-3 checks nothing is left |
| The decision rule keeps noise | median and every-pair win, with `min_gain` measured per metric (LH-I003-S01); the confirmation run against `main` stays mandatory downstream |
| The fixture is too easy to stand in for real benches | it tests the supervisor's decisions only; noise and timing are measured on the Mac in LH-I003-S01 |

Rollback: revert the PR; the command and schema disappear and nothing else calls them yet.

## Questions for the owner

None. Q1 to Q3 of AH-I011 were answered on 2026-12-22; the rest are defaults in the INTENT.
