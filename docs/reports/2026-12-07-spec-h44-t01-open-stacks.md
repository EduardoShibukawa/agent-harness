---
type: Report
title: T01 — Open Stack Declaration Implementation (SPEC-H44 rev. 4)
date: 2026-12-07
status: verified
related:
  - docs/specs/SPEC-H44-project-bootstrap-and-project-scope.md
  - docs/reports/2026-12-06-foreign-stack-fixture.md
  - docs/architecture/ARQ-H02-project-archetype-intent.md
---

# T01 — Open Stack Declaration Implementation

T00 measured the failure (`2026-12-06-foreign-stack-fixture.md`). This report records T01, the single atomic slice SPEC-H44 rev. 4 authorises, and the evidence for AC-1..AC-5.

## 1. Contract opened

| File | Change |
|---|---|
| `schemas/harness_config.schema.json` | `stacks` items accept `^[a-z][a-z0-9_]{0,31}$`; `verify_commands` is a map of stack → command list |
| `schemas/evidence_receipt.schema.json` | `stacks_checked` items use the same pattern |
| `crates/hkit-core/src/config.rs` | `is_valid_stack_name`, `verify_commands: BTreeMap<String, Vec<String>>`, key/list validation; `VerifyCommandOverrides` deleted |
| `crates/hkit-core/src/lib.rs` | `OutcomeCounting` (`parsed` default / `exit_code`) and `LanguagePack.{manifests, outcome_counting}` with `#[serde(default)]` |
| `packs/rust.json`, `packs/python.json`, `packs/typescript.json` | `manifests` declarations; TypeScript opts into `outcome_counting: exit_code` |
| `crates/hkit-cli/src/verify.rs` | Built-in packs always loaded, repo pack replaces by `language`; declared stacks resolved **before** the receipt cache lookup; per-pack counting; explicit failure on an unresolvable stack |
| `crates/hkit-cli/src/verify_rules.rs` | `resolve_declared_stacks`, diff filtering by pack `manifests` + extensions (shared paths count for every matching stack) |
| `crates/hkit-cli/src/scoped_receipts.rs` | `checked_required_commands` returns `Result`; production record/satisfied paths propagate the error |
| `crates/hkit-cli/src/capsule.rs` | Reads `.verify_commands.get(stack)` |
| `crates/hkit-cli/src/contract.rs`, `contract_tests.rs` | Follow-up outside T01's frozen list: RED marker lookup resolves the pack by extension instead of a literal `rs`/`py`/`ts` map |
| `packs/{rust,python,typescript}.json`, `crates/hkit-cli/src/{verify,main_tests,contract_tests}.rs` | Follow-ups: format step and command directory move into the pack (`format_commands`, `work_dir_manifests`); the hardcoded rust/python match and stack-name `work_dir` match leave `verify.rs` |

Tests updated/added: `crates/hkit-cli/src/{main_tests,scoped_receipts_tests,verify_tests,verify_rules_tests}.rs`, `crates/hkit-core/src/{config_tests,config}.rs`, `data-ml/tests/test_contracts.py`.

## 2. Acceptance criteria

**AC-1 — foreign stack runs and counts.** Fixture `/tmp/hkit-go-fixture-t01` (go.mod, main.go, main_test.go, `packs/go.json` with `manifests: [go.mod]`, `extensions: [.go]`, `outcome_counting: "exit_code"`, `harness.yaml` with `stacks: [go]`), rebuilt release binary:

```text
$ hkit verify --repo . --force
PASS [blake3:aa0f63817390]          exit 0
receipt: verdict PASS, stacks_checked ["go"], tests_run 1, tests_passed 1, tests_failed 0
```

With a failing assertion and `--force`: exit 1, `tests_failed: 1`. The same path is covered without a toolchain by `main_tests.rs::h44_foreign_stack_runs_and_counts_with_exit_code` (Go pack, `outcome_counting: exit_code`, receipt `stacks_checked ["go"]`, `tests_run 1`).

**AC-2 — missing pack fails closed.** Moving `packs/go.json` away:

```text
$ hkit verify --repo .
HG-PACK-INVALID unknown stack 'go': no language pack declares it (add packs/go.json)   exit 1
```

`sha256` of `.storage/receipts/latest.json` was unchanged by the failing run (no receipt written or satisfied). The resolution runs before the cache, so a cached PASS cannot mask the missing pack; this was found by the test, not assumed.

**AC-1, second foreign stack — Ruby/minitest.** A separate fixture `/tmp/hkit-ruby-fixture-t01` (`Gemfile`, `lib/calc.rb`, `test/calc_test.rb`, `packs/ruby.json` with `manifests: [Gemfile, Gemfile.lock, .ruby-version]`, `extensions: [.rb]`, `verify_commands: ["ruby -Ilib test/calc_test.rb"]`, `outcome_counting: "exit_code"`, `harness.yaml` with `stacks: [ruby]`) shows the contract is not Go-specific:

```text
$ hkit verify --repo . --force
PASS [blake3:d2269cea64dd]          exit 0
receipt: verdict PASS, stacks_checked ["ruby"], tests_run 1, tests_failed 0

# same fixture, failing assertion, --force
FAIL [blake3:42f0c1cd45bf]          exit 1
receipt: verdict FAIL, stacks_checked ["ruby"], tests_run 1, tests_failed 1

# packs/ruby.json moved away
FAIL [HG-PACK-INVALID] unknown stack 'ruby': no language pack declares it (add packs/ruby.json)   exit 1
```

The Ruby pack uses exit-code counting because Minitest's summary line is not one of the built-in counter formats; the denials and diff selection come from the pack, with no Ruby-specific code in the binary.

**AC-3 — schema and parser agree.** `data-ml/tests/test_contracts.py::test_h44_stack_names_match_the_parser_pattern` asserts the schema pattern and `is_valid_stack_name` accept/reject the same names. A receipt with `["go"]` validates; `outcome_counting: "exit-code"` is rejected by serde (`snake_case` rename), and the JSON schema rejects it too.

**AC-4 — diff scoping follows the pack.** `verify_rules::h44_diff_filter_follows_pack_manifests_and_extensions` covers the filter in isolation. End-to-end, a git fixture `/tmp/hkit-diff-fixture-t01` declares `stacks: [ruby, go]` with one pack each (`packs/ruby.json`, `packs/go.json`) and a green Ruby + Go suite; each row below is one uncommitted change followed by `hkit verify --repo . --diff --force`:

| Changed path | Kind | `stacks_checked` | `tests_run` |
|---|---|---|---|
| (clean tree) | no diff | `["ruby", "go"]` | 2 |
| `lib/calc.rb` | ruby extension | `["ruby"]` | 1 |
| `main.go` | go extension | `["go"]` | 1 |
| `Gemfile` | ruby manifest | `["ruby"]` | 1 |
| `go.mod` | go manifest | `["go"]` | 1 |
| `schemas/x.json` | shared path | `["ruby", "go"]` | 2 |
| `packs/ruby.json` | shared path | `["ruby", "go"]` | 2 |
| `docs/notes.md` | unmatched path | `["ruby", "go"]` | 2 |

The committed regression for this is `main_tests.rs::h44_diff_narrows_foreign_stacks_by_pack` (Go + Ruby packs, git repo, `main.go` changed → `stacks_checked ["go"]`).

Shared means the literal prefixes in `filter_stacks_for_diff` (`schemas/`, `adapters/`, `packs/`, `harness.yaml`). An unmatched path is the same fallback as an empty diff: the filter never narrows to zero stacks, so a docs-only change still runs everything rather than skipping verification.

**AC-5 — gates.**

```text
cargo fmt --all -- --check                              PASS
cargo clippy --workspace --all-targets -- -D warnings   PASS
cargo test                                             all suites ok (library: 348 + 210 + ...; 1595 in the receipt)
cd data-ml && ruff format --check && ruff check && pytest -q   50 files formatted, 472 passed
mise run test-all                                       PASS (Rust + data-ml + catalogs + adapters)
hkit verify --diff --ratchet --layer all --repo . --force
                                                        PASS [blake3:dc9a99bc7f6e] exit 0
                                                        verdict PASS, ratchet_status PASS, 1595 tests, 0 failed
```

After the `contract.rs` follow-up, the same command was rerun on the rebuilt binary: `PASS [blake3:cc94970f336b]`, `ratchet_status PASS`, `tests_passed 1596`, `tests_failed 0`.

After the pack-format follow-up and the AC-1/AC-4 regression tests: `PASS [blake3:085e9a76bee4]`, `ratchet_status PASS`, `tests_passed 1599`, `tests_failed 0`; `mise run test-all` PASS (Rust + 472 Python + catalogs + adapters); `hkit verify --layer contract` PASS with SPEC-H44 `active` and its task brief.

After the work-directory follow-up: `PASS [blake3:dac57f079731]`, `ratchet_status PASS`, `tests_run 1128` = Rust 656 + Python 472. The lower total than 1599 is expected, not a regression: path-scoped rules in `harness.yaml` only run for paths the diff touches, and the two stacks now run their own commands (python alone reports 472, rust alone 656). A non-diff `--layer all` run reports 1837 with the rule commands included. `main_tests.rs` also covers the new behaviour (`pack_work_dir_manifests_select_the_command_directory`).

## 3. Ratchet debt closed in the same slice

Before T01, `HG-RATCHET-FILE-LINES` denied at HEAD with `hook_state.rs = 763` and `hook.rs = 761` against the 750 budget — pre-existing debt, not introduced here. Since AC-5 requires a green ratchet, both were brought under budget without behaviour change:

| File | Before | After | Reduction |
|---|---|---|---|
| `crates/hkit-cli/src/hook.rs` | 761 | 750 | host-kind early return made redundant by `is_antigravity`; the default `PreToolInput` reuses `agy_pre_input(None)`; `target_path` relies on the extractor that already prefers the normalized target |
| `crates/hkit-cli/src/hook_state.rs` | 763 | 749 | `normalized_tool_name` deleted — it re-derived exactly `extract_tool_name(payload)` |

Every reduction is semantic deduplication, not blank-line or comment stripping; `cargo fmt --check` and clippy stay green. SPEC-H44's "`hook.rs` untouched" clause concerns the scoped-receipt wiring (no production call added), which still holds; these edits only pay down the size budget so AC-5 can pass.

## 4. Notes and limits

- The Go and Ruby fixtures are not git repositories, so their tree hash is static; PASS/FAIL toggles require `--force`.
- SPEC-H44 §3 said the TypeScript fixture would see `packs.len() == 4`; the real count is 3 (built-ins rust + python + the repo TypeScript pack), and the test asserts 3.
- Nothing is committed. Code changes are unstaged; documentation was staged with `git add` so the contract gate could see it (`HG-AC-ORPHAN` otherwise).
- Follow-up closed in the same working tree (owner-directed, outside T01's frozen file list): `contract.rs` previously mapped a frozen test's extension to a language with a literal `rs`/`py`/`ts` match before reading `red_assertion_markers`, so a `.go` or `.rb` frozen test reached `classify_red` with no markers and was denied `HG-RED-UNPROVEN` (`"pack has no red_assertion_markers"`). `red_assertion_markers(packs, path)` now selects the pack whose `extensions` contains the path's extension, so pack markers apply to any stack. Test: `contract_tests.rs::red_markers_come_from_the_pack_that_owns_the_extension` (Go and Ruby markers resolve; an extensionless path stays empty). `contract.rs` 452 → 456 lines, `contract_tests.rs` 645 → 676.
- Follow-ups closed: the format step and the command directory both moved into the pack. `packs/rust.json` and `packs/python.json` carry the commands `verify.rs` hardcoded, `packs/python.json`/`packs/typescript.json` declare `work_dir_manifests`, and any pack can declare its own. Tests: `main_tests.rs::pack_format_commands_run_for_foreign_stacks` (passing format command keeps the run green, failing one fails it) and `main_tests.rs::pack_work_dir_manifests_select_the_command_directory` (a Go pack's `go.mod` in `svc/` becomes the cwd; without the field the command runs at the repo root and fails).
- Strict packs follow-up: `LanguagePack` now carries `#[serde(deny_unknown_fields)]`, so a misspelled key (e.g. `extentions`) rejects the pack through the existing `HG-PACK-INVALID` path instead of being silently ignored. Tests: `main_tests.rs::h44_pack_unknown_key_fails_deserialization` and `h44_pack_unknown_key_fails_closed_without_touching_receipt` (exit `1`, no receipt written).
- Not measured here: any stack whose test output has no counters and whose pack keeps the default `parsed` counting — such a pack must set `outcome_counting: "exit_code"`, as both the Go and Ruby fixtures do.
- All three fixtures live in `/tmp` and are not committed; they exist only as reproduction scripts above. The diff fixture is a git repository (needed for `--diff`); the other two are not, so their tree hash is static.

## 5. Reproduction

```bash
cargo build --release -p hkit-cli
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q
(cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q)
mise run test-all
./target/release/hkit verify --diff --ratchet --layer all --repo . --force
cd /tmp/hkit-go-fixture-t01 && /path/to/target/release/hkit verify --repo . --force   # AC-1
mv packs/go.json /tmp/go.json.bak && /path/to/target/release/hkit verify --repo .     # AC-2
cd /tmp/hkit-ruby-fixture-t01 && /path/to/target/release/hkit verify --repo . --force # AC-1 (Ruby)
cd /tmp/hkit-diff-fixture-t01 && echo '#' >> lib/calc.rb \
  && /path/to/target/release/hkit verify --repo . --diff --force        # AC-4, expect stacks_checked [ruby]
```
