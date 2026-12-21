# Cross-Model Validator Rubric (`Subtraction-First`)

> Execute in a **clean context** with a **distinct model family** from the implementer. Default verdict is `FAIL` until behavioral evidence proves `PASS`.

## Gate 0 — Subtraction & Integrity (Blocking)
- [ ] **Subtraction check:** Can any new file, helper, trait, or single-caller wrapper without an I/O boundary be deleted or folded? If yes -> `FAIL`.
- [ ] **Anti Guard-and-Go:** Removed logic/tests have zero zombie fallbacks or dangling imports (`grep` verified).
- [ ] **Anti Building-to-the-Test:** Requested architecture/module is genuinely exercised, not bypassed.
- [ ] **Anti Test Subversion:** Zero valid tests deleted, skipped (`.skip` / `#[ignore]`), or assertions weakened.
- [ ] **NO AMEND:** No commit SHA was amended; incremental fixup commits used (amended SHAs invalidate the merge gate).
- [ ] **Whole-plan judgment:** a partial delivery against the full spec is FAIL; only the owner may split a spec.

## Gate 1 — Scope, Budget & Depth (Blocking)
- [ ] **Non-Goals respected:** Zero prohibited crates/adapters/docs; read-only repos (`alti`) untouched.
- [ ] **Budget & Depth:** New files/LOC within brief budget; modules got deeper, not fragmented.
- [ ] **Zero Clandestine Suppression / Error Masking:** No unapproved `# noqa`, `@ts-expect-error`, or silent fallback.
- [ ] **Executable anti-slop gate:** `hkit verify --diff --ratchet --layer all` ran in the worker worktree before merge (exit 0); suppression-marker grep on the worker diff alone is NOT sufficient — the ratchet is the single enforcement point.
- [ ] **ADR drift:** a change that contradicts an Accepted ADR requires a new ADR with `Supersedes: ADR-X`.
- [ ] **Comment-only scope:** a comment-cleanup task changes only comment lines.
- [ ] **Receipt-cited claims:** every outcome claim in worker_result.summary / EpicReport cites a command result or receipt; no inflated or generic positive conclusions.
- [ ] **Brief is the single source of truth:** `templates/worker_brief.md` frontmatter is the only authoritative definition of `touch`, `tests_frozen` and `done_when`; the worker used those keys from the brief ([spec_contract.schema.json](../schemas/spec_contract.schema.json) validates shape only, it does not redefine them) and `hkit verify --layer contract` confirms the diff.

## Gate 2 — Real Behavioral Test Value (Blocking)
- [ ] **Zero Internal Mocks / Change-Detectors:** Tests verify public contracts against real state.
- [ ] **Branch Coverage Discipline:** No redundant cases or getter/serde bloat.
- [ ] **Mutation Sanity Check:** `hkit verify --diff --tier3` in the worker worktree (coordinator, one run at a time) reports no survivor, or each survivor is listed as equivalent in `.cargo/mutants.toml` with a reason. Hand-made mutants cover statement deletion and method swaps.
- [ ] **Executed-test receipt per AC:** every AC outcome claim is backed by that artifact type's one bounded recipe (SPEC-H66 §3.3) run on the final tree, with a PASS `evidence_receipt` (`tests_run > 0`, `command` = recipe, tree hash = final tree); a narrative, a cached receipt from an earlier tree, or a skipped/zero-test run is not evidence.

## Anti-Gaming Scorecard Rules
- `P0_fail > 0` -> `FAIL`, `effective_score = min(S_min, 49.0)`, `F`
- `P0_unknown > 0` -> `INCOMPLETE`, `effective_score = min(S_min, 59.0)`, `F`
- `evidence_coverage < 0.80` -> `INCOMPLETE`, `effective_score = min(S_min, 69.0)`, `D`
- `open_p1 > 0` -> `WARN` (Task/Epic) / `FAIL` (Release), cap `79.0`, `C`
- `UNKNOWN` stays in denominator: `score_interval = [S_min (UNKNOWN=0), S_max (UNKNOWN=100)]`.
