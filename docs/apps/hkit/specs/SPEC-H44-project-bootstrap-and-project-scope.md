---
type: Spec
id: SPEC-H44
title: Open Stack Declaration — Pack-Driven Verification for Any Toolchain
description: "hkit loads packs and runs per-path rules, but a repository outside rust/python/typescript cannot declare itself, and five adjacent code paths hardcode those three names. Revision 4 proposes one atomic slice - open the stacks schema in both schemas, make verify_commands a map, merge (not replace) built-in packs, carry manifests and counting mode in the pack, fail closed on an unknown stack in verify and in the production scoped-receipt paths - measured first by T00 on a real Go fixture through full hkit verify."
rag_index: false
tags: [spec, packs, toolchain, verify, schema]
related:
  - docs/architecture/ARQ-H02-project-archetype-intent.md
  - crates/hkit-core/src/config.rs
  - crates/hkit-core/src/lib.rs
  - crates/hkit-cli/src/verify.rs
  - crates/hkit-cli/src/verify_rules.rs
  - crates/hkit-cli/src/scoped_receipts.rs
  - schemas/harness_config.schema.json
  - schemas/evidence_receipt.schema.json
  - packs/typescript.json
  - CONVENTIONS.md
created: 2026-12-06T00:00:00Z
updated: 2026-12-07T00:00:00Z
horizon: V2
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3, AC-4, AC-5]
---

# SPEC-H44 — Open Stack Declaration (rev. 4)

> **Draft for judgement, 2026-12-06, revision 4.** Revision 1 failed all gates; revision 2 failed on five P0s; revision 3 failed on two factual P0s — it claimed a production deny in `hook.rs:581`, which is `#[cfg(test)]`, and omitted a test file its own signature change would break. [ARQ-H02](../../../architecture/ARQ-H02-project-archetype-intent.md) rev. 3 passed and is unchanged. §7 records every cut. Default verdict is `FAIL`; §6 is the part to attack.

## 1. Scope

One change: a repository may declare any stack name that names a loaded pack, and hkit executes and counts that pack's commands instead of silently skipping it. Nothing else.

Untouched by this spec: hook policy and the pre-tool path, ratchet, layers, Medallion, `.storage/` layout, `run_init`/`hkit init`, `hkit doctor`, `detect_repo_stacks`, the receipt schema beyond `stacks_checked`.

## 2. Context — where the three names are hardcoded

| # | Blocker | Where |
|---|---|---|
| G1 | `stacks` is an enum; receipts repeat it | `schemas/harness_config.schema.json:25-31`; `schemas/evidence_receipt.schema.json:33-37` |
| G2 | `verify_commands` is a three-field struct | `VerifyCommandOverrides`, `crates/hkit-core/src/config.rs:22-44`; schema `:33-53`; three call sites (`verify.rs`, `scoped_receipts.rs:93`, `capsule.rs:45`) |
| G3 | A repo `packs/` directory **replaces** the built-ins | `crates/hkit-cli/src/verify.rs:64-88` |
| G4 | Only a stack named `typescript` may pass with zero parsed counters | `crates/hkit-cli/src/verify.rs:587-597` |
| G5 | Diff filtering hardcodes three extension sets **and** three manifests | `crates/hkit-cli/src/verify_rules.rs:201-231`; `packs/rust.json:3` lists only `[".rs"]`, `packs/python.json:3` only `[".py"]`, so a pack-only rewrite would silently drop `Cargo.toml`/`Cargo.lock`/`pyproject.toml` detection |
| G6 | A stack without a pack is skipped silently, on two independent paths | `crates/hkit-cli/src/verify.rs:555-557`; `crates/hkit-cli/src/scoped_receipts.rs:97-101`, reached from `end_gate.rs:153` (`scoped_receipts_satisfied`) and `hook_state.rs:271` (`record_scoped_receipt`) — not from `hook.rs:581`, which is `#[cfg(test)]` |

## 3. Design

### 3.1 Stack names, in both schemas

- `stacks.items` → `{"type": "string", "pattern": "^[a-z][a-z0-9_]{0,31}$"}`; `minItems: 1` stays.
- `stacks_checked.items` in `schemas/evidence_receipt.schema.json` → the same pattern.
- `validate_harness_config` (`crates/hkit-core/src/config.rs:293`) replaces `VALID_STACKS.contains(...)` with the same pattern, so parser and schema accept and reject the same names.

### 3.2 `verify_commands` becomes a map

`HarnessConfig.verify_commands` becomes `BTreeMap<String, Vec<String>>` with `#[serde(default)]`; `VerifyCommandOverrides` and `for_stack` are deleted. The three call sites become `.get(stack).map(Vec::as_slice)`. The schema's three properties become `additionalProperties: {type: array, minItems: 1, items: {type: string, minLength: 1}}` with `propertyNames: {pattern: ...}`.

`validate_harness_config`'s three-arm loop becomes one loop over the map: every key must match the pattern, every list must be non-empty, no entry may be blank. The existing rejection of `verify_commands: {python: []}` is preserved.

### 3.3 Built-ins are a floor

`load_active_packs` always loads the three embedded packs, then overlays `<repo>/packs/*.json`; a repo pack replaces a built-in with the same `language`; two repo packs declaring the same `language` → `HG-PACK-INVALID`, exit `1`. Deleting the `is_dir() ... else` branch is the change.

### 3.4 Counting mode is a pack enum, not a string

```rust
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeCounting { #[default] Parsed, ExitCode }
```

`LanguagePack.outcome_counting: OutcomeCounting` with `#[serde(default)]`; `ActivePack` carries it; `packs/typescript.json` sets `"exit_code"`, replacing the `stack == "typescript"` branch. A typo such as `"exit-code"` fails deserialization, so the pack is reported invalid by the existing `HG-PACK-INVALID` path — no new validation function, no `crates/hkit-core/src/verify.rs` change.

`exit_code` keeps today's TypeScript semantics: a command that exits `0` with no parsed counters counts as one passing outcome. That weakness is stated in §6 R2, not hidden.

### 3.5 Manifests travel with the pack

`LanguagePack.manifests: Vec<String>` with `#[serde(default)]`, mirrored on `ActivePack`. Built-in packs carry exactly today's hardcoded set — `Cargo.toml`, `Cargo.lock` for rust; `pyproject.toml` for python; none for typescript — so `filter_stacks_for_diff` keeps current behaviour byte-for-byte, and a go pack can declare `go.mod`.

`filter_stacks_for_diff(repo, stacks, packs)` selects a declared stack when a changed path ends with one of its `manifests` or one of its `extensions`. The shared-path rule (`schemas/`, `adapters/`, `packs/`, `harness.yaml` → all stacks) is unchanged.

### 3.6 An unknown stack fails closed on the paths that run commands

A new crate-private helper lives in **`crates/hkit-cli/src/verify_rules.rs`** (565/750), not in the 727/750 `verify.rs`:

```rust
pub(crate) fn resolve_declared_stacks(
    cfg: Option<&HarnessConfig>, packs: &[ActivePack], repo: &Path,
) -> Result<Vec<String>, String>   // Err carries HG-PACK-INVALID detail
```

It returns the configured stacks (or `detect_repo_stacks`) after rejecting any name with no loaded pack.

- **`hkit verify`** calls it before executing anything; `Err` → `emit_early_fail(HG-PACK-INVALID)` + exit `1`. The silent `continue` at `verify.rs:555-557` becomes an explicit failure of the run rather than a skip.
- **Scoped receipts, production paths only**: `record_scoped_receipt` (`hook_state.rs:271`) and `scoped_receipts_satisfied` (`end_gate.rs:153`) use a new `checked_required_commands(repo) -> Result<Vec<String>, String>` that propagates both `load_active_packs`' error (instead of `unwrap_or_default()`) and `resolve_declared_stacks`' error. On `Err`: no receipt is recorded and `satisfied` returns `false`, so the completion gate stays closed.
- **`required_commands` keeps its `Vec<String>` signature.** Its only remaining caller is the `#[cfg(test)]` helper at `hook.rs:581`, and `hook.rs` is already 761 lines; changing the public signature would force editing a file that is over the 750-line ceiling (§5). The lossy function becomes a one-line facade over the checked one.

### 3.7 Untouched, explicitly

`hkit init` / `run_init`, `hkit doctor`, `--dry-run`, archetypes, per-project identity, `.storage/` namespacing, hook policy. No new subcommand, no new module, no new file outside `packs/` and `schemas/`.

## 4. Acceptance Criteria

- **AC-1 (real verification, no shortcut).** Go fixture (`go.mod`, one package, one passing test), `packs/go.json` with `manifests: ["go.mod"]`, `outcome_counting: "exit_code"`, `verify_commands: ["go test ./..."]`, and a config that is `hkit init` output plus `stacks: [go]`: `hkit verify --repo <fixture>` exits `0`, the written receipt has `stacks_checked == ["go"]` and `tests_run > 0`, and no `--layer` flag is passed. With the test failing, the same command exits `1` and `tests_failed > 0`.
- **AC-2 (floor preserved, unknown fails closed, no receipt written).** With `packs/go.json` present, four packs load; with it removed and `stacks: [go]`, `hkit verify` exits `1`, stderr contains `HG-PACK-INVALID`, and `.storage/receipts/latest.json` is byte-identical to its pre-run content (the assertion that `emit_early_fail` writes none). On the same fixture, `scoped_receipts_satisfied` returns `false` and `record_scoped_receipt` leaves the scoped-receipt store unchanged.
- **AC-3 (schema and parser agree).** A parameterized test over accepted `stacks` (`go`, `c_sharp`, `elixir`) and rejected ones (`Go`, `../go`, `go/go`, empty, `a-b`), plus the same names as `verify_commands` keys, asserts the JSON schema (`jsonschema`, in `data-ml/tests/test_contracts.py`) and `parse_harness_config` return the same accept/reject; a receipt with `stacks_checked: ["go"]` validates; a pack with `outcome_counting: "exit-code"` is rejected as an invalid pack.
- **AC-4 (diff follows packs without losing manifests).** In a `stacks: [rust, python, go]` repo: `Cargo.toml` selects rust only, `pyproject.toml` selects python only, `go.mod` selects go only, `main.go` selects go only, `schemas/x.json` selects all three.
- **AC-5 (no regression, budget respected).** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -q`, `cd data-ml && uv run pytest -q`, `mise run test-all` and `hkit verify --diff --ratchet --layer all` are green; `crate_count == 2`; every touched `.rs` stays ≤ 750 formatted lines; `crates/hkit-cli/src/verify.rs` ends at ≤ 736 lines (727 + 4 `ActivePack` field lines + ~5 for the call site).

## 5. Slices

| ID | Files | Deps | Check |
|---|---|---|---|
| **T00** | `docs/reports/2026-12-06-foreign-stack-fixture.md` (fixture outside the tree) | — | Full `hkit verify` on the Go fixture with **no code change**; record exit code and the exact failing line |
| **T01** | `schemas/{harness_config,evidence_receipt}.schema.json`; `packs/{rust,python,typescript}.json`; `crates/hkit-core/src/{config,lib,config_tests}.rs`; `crates/hkit-cli/src/{verify,verify_rules,scoped_receipts,scoped_receipts_tests,capsule,main_tests,config_tests}.rs`; `data-ml/tests/test_contracts.py` | T00 | AC-1…AC-5 |

Delivered on top of this file list, with evidence in the T01 report and the task brief: `crates/hkit-cli/src/contract.rs` (RED markers resolved by pack extension instead of a literal rs/py/ts map), `crates/hkit-cli/src/verify_tests.rs` (AC-5 budget citation) and pack-declared `format_commands` so the format step is no longer hardcoded in `verify.rs`. The ACs are unchanged.

T01 is one slice because it is one type migration: removing `VerifyCommandOverrides`, changing `verify_commands`' type and adding two `LanguagePack` fields breaks every constructor and call site at once, so any split leaves `cargo test -q` red in the middle. The five-file grouping of rev. 1/2 is waived for that reason (same lesson as SPEC-H06 T03a). The listed test files are not optional:

- `crates/hkit-core/src/config_tests.rs:220` moves `stacks: [golang]` from the rejected list to an accepted case; `:237` constructs the deleted type.
- `crates/hkit-cli/src/config_tests.rs:375` constructs the deleted type.
- `crates/hkit-cli/src/main_tests.rs:30-42` constructs `LanguagePack` (its `valid_ts_pack()` must set `OutcomeCounting::ExitCode`, or `:156-179` fails with `tests_run == 0`) and `:83` asserts `packs.len() == 1`, which becomes 4.
- `crates/hkit-cli/src/scoped_receipts_tests.rs:42` asserts `required_commands`; the signature is unchanged, so it keeps compiling and gains the AC-2 negative test.
- `data-ml/tests/test_contracts.py:162,399` already validates `harness_config` and `evidence_receipt` with `jsonschema`; AC-3 extends it.

**Not in T01:** `crates/hkit-cli/src/hook.rs` (761 lines, `#[cfg(test)]` helper only — untouched by design), `hkit-cli/src/cli.rs` and `main.rs` (no new flag or subcommand).

## 6. Risks and questions for the judge

- **R1 — A repo still controls its own commands.** Merging packs removes the *accidental* deletion of built-ins; it does not make a repo-local pack trustworthy, and a repo can already write `packs/rust.json` with `echo 1 passed`. Hash-pinning or declaring packs in `harness.yaml` is a separate decision.
- **R2 — `exit_code` counting is a weaker claim than `parsed`.** It generalises the existing `stack == "typescript"` behaviour (`verify.rs:595`). The spec adopts it as a fail-closed enum (§3.4) and AC-1 asserts `tests_run > 0`; what it cannot prove is how many tests ran. The alternative — per-language output parsers — is the hardcoding this spec removes.
- **R3 — `^[a-z][a-z0-9_]{0,31}$` forbids `c++`, `c#`, `f#`.** Those are named `cpp`, `csharp`, `fsharp`; the name is an identifier, not a display name. Parity between schema `propertyNames` and `validate_harness_config` is required by AC-3 and covers `verify_commands` keys too.
- **R4 — Behaviour change on the production scoped-receipt path, not on the pre-tool path.** With a typo in `stacks`, `scoped_receipts_satisfied` now returns `false` and no receipt can be recorded, so the completion gate stays closed until the typo is fixed. `hook.rs` is not touched: its only call site is `#[cfg(test)]`.
- **R5 — No measured evidence yet.** T00 is the measurement; T01 the proof; AC-5 the regression gate.

## 7. Cuts from revisions 1–3

| Item | Disposition |
|---|---|
| Rev. 3: production deny at `hook.rs:581` and §6 R4's "cannot run tools" claim | Cut. That function is `#[cfg(test)]`; the production paths are `end_gate.rs:153` and `hook_state.rs:271` |
| Rev. 3: changing `required_commands` to `Result` | Cut. It would force editing a 761-line file; replaced by the `checked_required_commands` sibling (§3.6) |
| Rev. 3: `resolve_declared_stacks` inside `verify.rs` with "does not gain lines" | Cut. It moves to `verify_rules.rs`; AC-5 states the arithmetic (≤ 736 of 750) |
| Rev. 3: AC-3 with no `jsonschema` test file in T01 | Cut. `data-ml/tests/test_contracts.py` is in T01 |
| Rev. 3: stale "ARQ-H02 rev. 2" reference | Cut |
| Rev. 2: `hkit bootstrap`, archetype table, `detect.rs`, `init --dry-run`, AC-6, T03 | Cut. Second scope, contradicted `run_init` untouched |
| Rev. 2: `hkit doctor` `missing_pack`/`unused_pack` | Cut. Orphan: no slice, no AC |
| Rev. 2: AC-2's "receipt records empty `cmds_ran`" | Cut. `emit_early_fail` writes no receipt, `EvidenceReceipt` has no `cmds_ran` |
| Rev. 2: T01/T02 split | Cut. It broke `cargo test -q` mid-slice |
| Rev. 2: `outcome_counting: String` | Cut. Fail-open; replaced by the enum |
| Rev. 2: pack-extensions-only diff filter | Cut. Dropped manifest detection; `manifests` added |
| Rev. 1: `PathCommandRule.project`, `resolve_project`, `projects:`, §2.3, T03 | Cut. No Rust caller; `library.py` has no `get()`, `_slug` rejects `/` |
| Rev. 1: `self_improve.py --project`, T04 | Cut. Never read Gold |
| Rev. 1: per-project `.storage/`, exit `2` on verify, `--layer contract` in AC-1, `.hkit/packs/` | Cut. Breaks ingestion; wrong exit code; `stackless_layer` runs nothing; path does not exist |
| Rev. 1: "≥ 2 projects" promotion rule, ADR-H06 as accepted base | Cut. Owner decision; ADR-H06 is Proposed |

## 8. Verification

```bash
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q
cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q
mise run test-all
hkit verify --diff --ratchet --layer all
# AC-1 (the one that counts):
cd /tmp/go-fixture && hkit verify --repo .   # exit 0, receipt tests_run > 0
```
