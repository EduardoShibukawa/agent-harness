---
kind: spec
id: AH-I011-S02
intent: AH-I011
milestone: R2
title: "Model proposer for the autoresearch supervisor: loopback endpoint, prompt within a context cap, full-file proposals, serve hooks"
state: running
exec: duet
priority: 3
depends_on: [AH-I011-S01]
needs_mac: false
draft: S02-proposer.draft.md
source: null
# Earlier approval (owner, 2026-12-23T11:42:26Z, spec_hash 35dae14e4b48) fell when the text changed.
approval:
  by: owner
  at: 2026-12-24T23:09:21Z
  spec_hash: 4e8ce2c8cf2fea7e846c2d40324e3dee9b1705fd34fa301bc7929d2b9346eae7
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEPhfC6Gv3uKmCEh2L2X9Fq1
  quote: "Go"   # reply to the two-item list that asked to approve AH-I011-S02 (cmsg_01UxSukBWj4nVfUtqr2oC2zEXBeEUd5WZ7m8Qg4TtNAmWA)
judge:
  verdict: ready
  family: openai
  model: codex-cli
  rubric: "RUBRIC v3 §C"
  spec_hash: 4e8ce2c8cf2fea7e846c2d40324e3dee9b1705fd34fa301bc7929d2b9346eae7
  at: 2026-12-24T22:26:10Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/147#issuecomment-8048820055
owner_only: false
pr: https://github.com/EduardoShibukawa/agent-harness/pull/147
updated: 2026-12-24
---

# AH-I011-S02 — Model proposer for the supervisor

## Why

Covers the proposer half of AH-I011's R2 done criterion: the supervisor of S01 takes candidates
only from a fixed list of patches; R2 needs it to ask a model for one edit per iteration. This
SPEC builds and tests that path in the cloud against a scripted stand-in server, with no real
model, no GPU and no Mac. The first run with the local Qwen4 model is LH-I003-S03, on the Mac,
which still waits for the AH-I008 entry gate and runs under exception E1 of AH-I008 (one job,
one lock, the proposer `serve` and the bench alternate, never together). Building the plumbing
before that gate follows AH-I008 D6: nothing here routes real work to the local model.

## Scope

In:

1. **Contract.** `program.md` gains an optional `proposer` block. `kind: patches` (default)
   keeps S01's behavior. `kind: openai_compatible` needs `base_url`, `model`,
   `max_context_tokens`, `max_output_tokens`, `timeout_s`, and takes optional `start_cmd` and
   `stop_cmd`. `base_url` must be `http://127.0.0.1:<port>/v1` or `http://localhost:<port>/v1`:
   any other host is an error, so the loop can never call a hosted or paid API (owner's NG2).
   The schema `schemas/autoresearch_program.schema.json` documents the block.
   `run --candidates` becomes optional: `kind: patches` requires it (exit 2 without it) and
   `openai_compatible` does not use it.
2. **Prompt (core, Sans-IO).** One user message built from, in this order: the contract body
   (prose), the current best `target_file` in one fenced block, the last 15 ledger rows (fewer
   at the start), and fixed answer instructions. Size estimate: bytes divided by 3, rounded up.
   `check` fails with exit 2 when the prompt at iteration 1 plus `max_output_tokens` exceeds
   `max_context_tokens`; during a run the same overflow gives a `NOPROPOSAL` row with reason
   `context`.
3. **Answer format (core, Sans-IO).** The model answers with one line `HYPOTHESIS: <text>`
   (at most 200 characters, kept in the ledger) and exactly one fenced block holding the whole
   new `target_file`. Anything else (no hypothesis line, zero or two fenced blocks, an empty
   block, a block equal to the current best) is `NOPROPOSAL` with reason `parse` or
   `unchanged`. The supervisor writes the block to `target_file` only; the model's text is never
   passed to a shell, never used as a path and never written anywhere else.
4. **Call (CLI).** Hooks run without a shell-expanded model text and with `AR_OUT_DIR` set to
   `--out`, so the fixture hooks write `hooks.log` there. Per iteration: run `start_cmd` if set; wait up to `timeout_s` for
   `GET <base_url>/models` to answer; send `POST <base_url>/chat/completions` (temperature 0,
   `max_tokens` = `max_output_tokens`) with `curl` from `PATH` as a child process in its own
   process group, the request body in a temporary file; run `stop_cmd` if set, and check that
   `<base_url>/models` no longer answers before gates and bench start. A call past `timeout_s`
   is killed and gives `NOPROPOSAL` with reason `timeout`. A `stop_cmd` that leaves the server
   answering stops the run with exit 2 (the proposer and the bench must never run together).
5. **Ledger.** `NOPROPOSAL` joins the S01 verdicts; the `candidate` column holds `model:<n>`
   and a new last column `hypothesis` holds the model's line (tabs and newlines replaced by
   spaces). Each request body is saved as `<out>/prompts/<iter>.json` for audit.
6. **Fixture** `tests/fixtures/autoresearch/proposer/`: `fake_server.py` (Python standard
   library, binds 127.0.0.1 on a given port, answers `/v1/models` and `/v1/chat/completions`
   from a scripted list of answers, appends each request body to a log), `answers.jsonl` with
   six scripted answers, `program-llm.md` using the S01 fixture repo with
   `start_cmd`/`stop_cmd` that start and stop the fake server, and a `bench.sh` variant that
   fails when the fake server's port answers. The six answers, in order: a gain; no hypothesis line; a delay past
   `timeout_s`; the current file unchanged; a gain under `min_gain` whose hypothesis and file
   block carry the AC-5 text; an edit that makes `gate.sh` fail.

Out:

- Running the local Qwen4 model, any Mac job, the GPU lock and the E1 alternation on the real
  runner: LH-I003-S03.
- Choosing the model, the context cap or the `serve` preset: those come from AH-I008 and
  LH-I001-S04.
- Patch-format answers, multi-file proposals, tool calls, streaming, retries on a bad answer
  (a bad answer costs one iteration, by design).
- Any hosted API: the contract rejects non-loopback hosts.

## Done when

- [ ] **AC-1** `hkit autoresearch check` accepts `program-llm.md` (exit 0) and rejects, with
      exit 2, a copy whose `base_url` host is not loopback and a copy whose
      `max_context_tokens` is smaller than the first prompt plus `max_output_tokens`.
- [ ] **AC-2** A run of `program-llm.md` against the scripted answers writes six rows with
      verdicts `KEEP`, `NOPROPOSAL`, `NOPROPOSAL`, `NOPROPOSAL`, `REVERT`, `REVERT` and reasons
      that name, in order: the gain, `parse`, `timeout`, `unchanged`, `min_gain`, and the failing
      gate.
- [ ] **AC-3** The saved prompts show: every prompt holds the contract body's marker line; the
      prompt of iteration 2 holds the target file as kept by iteration 1; no prompt holds more
      than 15 ledger rows; every prompt's size estimate is at most `max_context_tokens` minus
      `max_output_tokens`.
- [ ] **AC-4** The proposer and the bench never ran together: the fixture `bench.sh` fails when
      the fake server's port answers and no row fails for that reason; `start_cmd` and
      `stop_cmd` each ran once per iteration (fixture hook log has six lines of each).
- [ ] **AC-5** Model text never reaches a shell: one scripted answer carries `$(touch
      /tmp/ar-s02-pwned)` and backticks in both the hypothesis and the file block; after the run
      that file does not exist, and the ledger holds the hypothesis text as data.
- [ ] **AC-6** Unit tests in `hkit-core::autoresearch_proposer` named `parse_valid`,
      `parse_no_hypothesis`, `parse_two_blocks`, `parse_empty_block`, `parse_unchanged`,
      `size_estimate_rounds_up` and `loopback_only` pass.
- [ ] **AC-7** The S01 fixture run with `kind: patches` still gives S01's verdicts
      (`KEEP REVERT SCOPE TIMEOUT REVERT`), and the same run
      without `--candidates` exits 2.
- [ ] **BC-1** Boundary check: AC-1 to AC-5 and AC-7 run the real `hkit` binary built from this
      tree and the real fake server as separate processes over HTTP on 127.0.0.1, not library
      calls or in-process mocks.

## Verifier

Run from the repo root in bash. Every command must exit 0.

```sh
cargo build -q -p hkit-cli || exit 1
H=./target/debug/hkit
F=tests/fixtures/autoresearch
P=$F/proposer
D=$(mktemp -d) || exit 1
export TMPDIR="$D"
rm -f /tmp/ar-s02-pwned
# AC-1 BC-1
$H autoresearch check $P/program-llm.md || exit 1
$H autoresearch check $P/bad-remote-host.md; test $? -eq 2 || exit 1
$H autoresearch check $P/bad-context-cap.md; test $? -eq 2 || exit 1
# AC-2 AC-3 AC-4 AC-5 BC-1
$H autoresearch run $P/program-llm.md --repo $F/repo --out $D/llm || exit 1
cut -f4 $D/llm/results.tsv | tail -n +2 | tr '\n' ' ' > $D/llm.v
test "$(cat $D/llm.v)" = "KEEP NOPROPOSAL NOPROPOSAL NOPROPOSAL REVERT REVERT " || exit 1
cut -f5 $D/llm/results.tsv | tail -n +2 > $D/reasons
i=0
for re in '^median gain .* >= min_gain' '^parse: ' '^timeout: ' '^unchanged: ' '< min_gain' '^gate failed: sh gate\.sh'; do
  i=$((i+1)); sed -n "${i}p" $D/reasons | grep -q -- "$re" || exit 1
done
python3 $P/check_prompts.py $D/llm $P/program-llm.md || exit 1
! grep -q 'proposer port open' $D/llm/results.tsv || exit 1
test "$(grep -c '^start' $D/llm/hooks.log)" -eq 6 && test "$(grep -c '^stop' $D/llm/hooks.log)" -eq 6 || exit 1
test ! -e /tmp/ar-s02-pwned || exit 1
grep -q 'ar-s02-pwned' $D/llm/results.tsv || exit 1
# AC-6
for t in parse_valid parse_no_hypothesis parse_two_blocks parse_empty_block parse_unchanged size_estimate_rounds_up loopback_only; do
  cargo test -p hkit-core "autoresearch_proposer::tests::$t" -- --exact > $D/t.log 2>&1 || { cat $D/t.log; exit 1; }
  grep -q "^test autoresearch_proposer::tests::$t \.\.\. ok$" $D/t.log || exit 1
done
# AC-7 BC-1
$H autoresearch run $F/repo/program.md --repo $F/repo --candidates $F/candidates --out $D/patches || exit 1
test "$(cut -f4 $D/patches/results.tsv | tail -n +2 | tr '\n' ' ')" = "KEEP REVERT SCOPE TIMEOUT REVERT " || exit 1
$H autoresearch run $F/repo/program.md --repo $F/repo --out $D/none; test $? -eq 2 || exit 1
```

`check_prompts.py` (fixture, standard library only) reads `<out>/prompts/*.json` and asserts
the AC-3 items: the marker line of the contract body in every prompt, iteration 1's kept file in
iteration 2's prompt, at most 15 ledger rows, and the size estimate under the cap.

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above | cloud | every command exits 0 |
| Rust | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q` | cloud | exit 0 |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |

## Dependencies and order

Front matter: depends_on: AH-I011-S01; needs_mac: false; priority: 3.

- Starts after AH-I011-S01 is `done`: it extends that supervisor, its fixture and its schema.
- Exception E1 is written in AH-I008 (merged in #90). This SPEC does not use it; LH-I003-S03
  does, after the AH-I008 entry gate.
- Delivered on PR #147. No other open PR touches the `autoresearch` modules, `cli.rs` or
  `hkit-core/src/lib.rs` (checked 2026-12-24). If one merges first, #147 merges `main`, keeps both
  changes and reruns the whole Verifier before review.

## Size and risk

- Risk class: **medium** (the supervisor now writes model text into a repo file; the text is
  confined to `target_file`, the endpoint to loopback, and no model text reaches a shell).
- 3 slices, the largest about 260 diff lines. New Rust code goes in its own module so every
  file stays under 750 formatted lines.

Touch files:

- `crates/hkit-core/src/autoresearch.rs`
- `crates/hkit-core/src/autoresearch_proposer.rs`
- `crates/hkit-core/src/lib.rs`
- `crates/hkit-cli/src/autoresearch.rs`
- `crates/hkit-cli/src/autoresearch_proposer.rs`
- `crates/hkit-cli/src/cli.rs` (`--candidates` optional)
- `schemas/autoresearch_program.schema.json`
- `data-ml/tests/test_autoresearch_program_schema.py`
- `tests/fixtures/autoresearch/proposer/` (new: `fake_server.py`, `answers.jsonl`,
  `program-llm.md`, `bad-remote-host.md`, `bad-context-cap.md`, `bench.sh`, `check_prompts.py`)

## Risks and rollback

| Risk | What limits it | Limit |
|---|---|---|
| The loop calls a hosted or paid API | `base_url` must be loopback (AC-1) | `check` exits 2 for any other host; 0 requests leave the machine |
| Model text runs as a command | it only becomes the content of `target_file`; requests go through a body file (AC-5) | the marker file does not exist after the run |
| The proposer server and the bench overlap | `stop_cmd` must leave the endpoint silent; the fixture bench fails if it answers (AC-4) | an endpoint that still answers ends the run with exit 2 before any gate or bench |
| The prompt grows past the model's window | size estimate checked before the run and per iteration (AC-1, AC-3) | estimate at most `max_context_tokens` minus `max_output_tokens`, else exit 2 or `NOPROPOSAL` `context` |
| A weak model wastes iterations | a bad answer is one `NOPROPOSAL` row | at most `max_iterations` rows and `job_budget_s` seconds per job |

Rollback: revert the PR, then run the AC-7 command of the Verifier with `--candidates`; it must
give S01's verdicts. `kind: patches` contracts keep working and nothing else calls the proposer.

## Questions for the owner

None. The architecture questions of AH-I011 (Q1 to Q3) were answered on 2026-12-22, and E1 is
recorded in AH-I008.
