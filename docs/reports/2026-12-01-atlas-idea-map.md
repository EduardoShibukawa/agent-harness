# atlas idea map (SPEC-H41 T01)

- **Date:** 2026-12-01
- **Spec:** SPEC-H41, AC-1 + AC-2 (Track A, read-only)
- **atlas:** github.com/bloodfeast/atlas tag `v0.13.0`, commit `427ee853892b432cb2b1db11b837a6b05a9a620a`, Apache-2.0; read from a shallow clone, never built, installed or run
- **Citation convention:** atlas citations are `path:line` relative to the atlas repo root at that commit; hkit citations are relative to this repo
- **Model used:** claude-sonnet-5-5 (T01a, M1-M5 and §4), T01b M6-M11

## 1. Summary
| # | mechanism | hkit group | closest hkit feature | first guess |
|---|---|---|---|---|
| M1 | Handles and digests for large tool output | context_economy | none (`hints.rs` only appends `additionalContext`; hkit never rewrites a tool result) | companion |
| M2 | Exact-range code reads (`symbol` tool, code index) | context_economy | none for the tool; `hkit intel --file` prints `path:line [kind] signature` (`docs/specs/SPEC-H31-symbol-map.md:37`) | skip as a port; companion only |
| M3 | Small-read symbol/cut annotations | context_economy | `crates/hkit-cli/src/hints.rs:141-146` (search hint `path:start-end name`) | port (Read cut-item note via `additionalContext` only) |
| M4 | Tool-list budget test | context_economy | `hints_tests.rs:255` (hint byte cap), `skills.rs:132` (skill <= 60 lines) | port (a bound test per injected surface) |
| M5 | PreToolUse command rewrite (exit tail) | safety / completion_proof interaction | none; hkit pre hooks only allow or deny | skip the rewrite; it is the main risk of the atlas arms |
| M6 | Relevance-gated recall (budget + floors) | context_economy | none for per-prompt recall (`hints.rs` is PostToolUse code hints; AGENTS.md is always loaded in full) | companion |
| M7 | Compaction cards + PreCompact instructions | context_economy | `post_compact_capsule` (`crates/hkit-cli/src/capsule.rs:146`) | skip |
| M8 | `--token-report` method | context_economy | SPEC-H29 accounting, `crates/hkit-core/src/context_budget.rs:80` | skip (counterfactual estimate; Track B uses measured `usage`) |
| M9 | Agent caps | new (adjacent to anti_loop) | none (`loop_guard`, `circuit_breaker` cap repetition, not concurrency) | skip |
| M10 | `--repeats` post-compact lookup tracking | context_economy | `post_compact_capsule` (value unmeasured, `feature-usage-signal.md:135`) | port (measurement script only) |
| M11 | Hook guard + budget watchdog | new (runtime property; closest group safety) | none (host `timeout` only; no internal deadline) | skip (fail-open conflicts with invariant 5) |

## 2. Output, reads and tool surface

Two corrections to the task brief, found while reading the source:

- In atlas, `lookup` is a **memory/notes** lookup (`src/tools.rs:162`; `wiki/Tools-reference.md:181`), not a code lookup. The code path is the `symbol` tool (`src/tools.rs:172-177`). M2 is therefore about `symbol`.
- The M4 docs and the M4 test disagree (see M4).

### M1 — Handles and digests for large tool output
- **What it does:** A PostToolUse hook swaps a large Bash, PowerShell, Read, Grep or Glob result for a digest (test totals and failure locations, compiler diagnostics, grep hits by file, a file outline) and stores the whole output under a handle such as `h:3f9a2c1b0e`. The model fetches slices with `recall key=h:ID item=|failures=|lines=|grep=`. The swap threshold is 12,000 bytes, or 3,000 bytes for `cargo` build and test output. A plain Read is digested only when it opens a tool-result or task-output file (`lean.route_read: outputs`), because agents re-read files after an outline. Handles live in a `handles/` folder next to the index database, and the database is `state/atlas.sqlite` under the OS data folder. The store is capped at 512 MB and 7 days, least recently used first out. Every error fails open, and the output is returned untouched.
- **Source (atlas @ 427ee85):** `src/hook_rewrite.rs:1-26` (it is a PostToolUse swap, not a PreToolUse rewrite, and it keeps each tool's output shape); `src/handles.rs:34-42` (caps 512 MB, 7 days, thresholds 12,000 and 3,000); `src/handles.rs:200` (`db.parent().join("handles")`); `src/dirs.rs:60-77` (`data_dir`, `default_db`); `hooks/hooks.json:27-30` (PostToolUse `mcp_tool` hook, matcher `Bash|PowerShell|Read|Grep|Glob|Edit|Write|AskUserQuestion`); `wiki/Handles-and-digests.md:7-8,49-55,57-60,72-75`.
- **hkit group:** context_economy.
- **Closest hkit feature:** none. hkit's PostToolUse output is only `additionalContext` (`crates/hkit-cli/src/hook.rs:403-409`), and `grep` finds no `updatedToolOutput` or `updatedInput` anywhere in `crates/` or `adapters/`. The nearest ideas are `hints.rs` (outline of large search hits) and `loop_guard` (`crates/hkit-core/src/loop_guard.rs`, repeated-read warnings).
- **Claimed effect and how atlas measured it:** the claim is a share, not a saving: shell reads were 36% of processed tokens in builder sessions (`sed -n` windows 55% of those) and build and test output 6% (`wiki/Token-savings-and-method.md:11-17`, `:31-32`; README:40-42). Digesting build output can save at most the 6% bucket (`wiki/Token-savings-and-method.md:31-32`). The share was measured with `cargo xtask attrib` on 69 pre-atlas builder sessions. No saving figure for routing alone is given; the closest, "Lookups 6.1x fewer tokens", is for lookups, not handles (`wiki/Token-savings-and-method.md:68`). All of it is self-reported, not reproduced. The Read case is logged "with no saving credited" (`wiki/Handles-and-digests.md:54-55`).
- **First guess:** **companion.** Rewriting a tool result needs `updatedToolOutput`, a handle store on disk and a 3,357-line digest module (`src/digest.rs`), none of which fits hkit's Sans-IO core, 2 crates and 750-line files. A small port of a digest for `cargo test` only is possible but is the opposite of subtraction-first.
- **Fit check (companion):**

| Constraint | yes/no/n.a. | Reason |
|---|---|---|
| Sans-IO core | n.a. | Nothing enters `hkit-core`; atlas runs beside hkit. |
| <= 750L | n.a. | No hkit file changes. |
| 2 crates | n.a. | No new crate. |
| Fail-closed | no | atlas fails open by design (`wiki/Handles-and-digests.md:57-60`); hkit gates stay fail-closed, but the digest can hide output hkit's gates never read. |
| Bronze read-only | yes | atlas writes only under its own data folder (`src/dirs.rs:60-71`); not read in depth. |
| No network at hook time | yes | The routing hook is local sqlite plus files. `atlas --setup` downloads model files separately (`NOTICE:20-23`). |

  **Smallest hkit change:** none for the companion arm; Track B only needs a Claude host with atlas installed. **Interaction with existing gates:** hkit post-hook reads `tool_response` only to extract error text (`crates/hkit-cli/src/hook_state.rs:340-350`), so a digest should not change its verdicts. Not verified: whether hkit's PostToolUse sees the original or the replaced output when both hooks fire (Track B). `loop_guard` counts reads in PreToolUse, before any rewrite.
- **Question for Track B:** per run, log tokens of tool output entering context (original bytes vs bytes after the swap), the number of `recall` calls and the number of re-reads of a handled file. Compare arms `none` and `atlas` on the same task, and check the verdict does not move in `hkit+atlas`.

### M2 — Exact-range code reads
- **What it does:** The `symbol` tool answers from a pre-sorted code index: definitions with kind and range, references with their caller, and impls, so the model reads `path:A-B` instead of guessing a window. The index comes from `rust-analyzer scip` (the only program atlas starts), from other SCIP indexers, or from an owned line scanner. Rust, WGSL, Protobuf, Go, TypeScript, JavaScript, C#, Python, Java, Kotlin and C++ are covered, with different depth. The one-line item is `Item {name, kind, line, end}`.
- **Source (atlas @ 427ee85):** `src/tools.rs:172-177` (the `symbol` tool, read-only, args `name`, `limit`); `src/code.rs:2461-2470` (`Item`), `:2472-2475` (`label`, `fn name 10-20`); `wiki/Code-index.md:15-33` (tool and example output), `:35-43` (rust-analyzer on a background thread, a `stale` line while pending), `:349-350` (coverage per language).
- **hkit group:** context_economy.
- **Closest hkit feature:** none for a query tool. `hkit intel --file` prints `path:line [kind] signature` from `extract_public_symbols` (`crates/hkit-core/src/verify.rs:406-428`, per `docs/specs/SPEC-H31-symbol-map.md:37`), `crates/hkit-cli/src/codeintel.rs` supplies tree-sitter spans (`SymbolSpan`, `enclosing_span` at `crates/hkit-core/src/intel.rs:112`), and SPEC-H31 injects a static symbol map as an opencode root instruction.
- **Claimed effect and how atlas measured it:** "Lookups 6.1x fewer tokens than grep and file reads, ratio of sums; 10.3x median, at v0.10.0" (`wiki/Token-savings-and-method.md:68`), command `atlas --config <atlas.json> --token-report`. The sample is 8,639 atlas answers against 96 pre-atlas lookup episodes, and "Not re-measured since v0.10.0". The same page says `lookup` and `symbol` were demoted to deferred tools because "12 calls a week did not pay for their 627 bytes" (`wiki/Tools-reference.md:26-32`), which is a usage warning for any query tool. Index accuracy tables are at `wiki/Code-index.md:357-385` (not checked). All self-reported, not reproduced.
- **First guess:** **skip** as a port (it needs a SCIP indexer, a background indexing thread and a database; hkit's static map from SPEC-H31 and `hkit intel --file` already cover the cheap part), and **companion** only through the atlas arms.
- **Fit check (companion):**

| Constraint | yes/no/n.a. | Reason |
|---|---|---|
| Sans-IO core | n.a. | Nothing enters `hkit-core`; atlas runs beside hkit. |
| <= 750L | n.a. | No hkit file changes. |
| 2 crates | n.a. | No new crate. |
| Fail-closed | no | atlas answers from the last good index and says `stale` while a root is pending, running or failed (`wiki/Code-index.md:42-43`); it never blocks a call. hkit's gates stay fail-closed. |
| Bronze read-only | yes | atlas indexes the configured code roots and writes under its own data folder (`wiki/Code-index.md:35-41`: the `rust-analyzer` log goes to `code/<root>.ra.log`; `src/dirs.rs:60-71`); not read in depth. |
| No network at hook time | yes | `symbol` is a local query over a prebuilt index. atlas spawns `rust-analyzer scip` as a child process on a background thread, at below-normal priority, with build scripts and proc macros off so no compiler runs (`wiki/Code-index.md:35-41`); that is outside hkit's hook path but is extra CPU and disk during a run. |

  **Smallest hkit change:** none. **Interaction with existing gates:** `symbol` is a deferred MCP tool, so hkit's hook matchers (`Bash|Edit|Write|MultiEdit|NotebookEdit|Read|Grep|Glob`, `adapters/claude_settings.json:2-42`) never see it: `loop_guard` does not count `symbol` calls, `hints.rs` does not fire on them, and no `HG-*` rule applies. A `symbol` answer can replace a Grep or Read that hkit would have counted, which lowers hkit's read counts without any hkit change.
- **Question for Track B:** log whether and when the agent calls `symbol` (deferred, so it needs a ToolSearch first: `wiki/Tools-reference.md:28-32`), and the read-window sizes (lines per Read) in `none` vs `hkit` vs `atlas`. A low call rate would confirm atlas's own finding.

### M3 — Small-read symbol/cut annotations
- **What it does:** For results small enough to pass whole, a PostToolUse hook annotates them from the code index. Each Grep content match line gets its enclosing item and range appended (`... [fn Store::open 8-30]`), a Read window that cuts an item gets one `additionalContext` line naming the cut items and where they end, and shell reads are parsed from the command (`grep -n`, `rg -n`, `sed -n 'A,Bp'`, `head`, `tail`, PowerShell equivalents). The content is never modified for Read, so line numbers and `Edit` strings stay exact. A file no code root holds, or one written after its root was indexed, is not annotated, so with no code index nothing changes. A `lean.annotate: false` setting turns it off.
- **Source (atlas @ 427ee85):** `src/hook_rewrite.rs:27-46` (module doc; the no-index skip is `:45-46`); `src/hook_rewrite.rs:781-815` (`annotate`: Grep rewrites `content`, Read returns only a context note); `src/hook_rewrite.rs:1084` (`shell_read`), `:1347` (`segments`), `:1473` (`annotate_grep`); `wiki/Code-index.md:319-328`.
- **hkit group:** context_economy.
- **Closest hkit feature:** `crates/hkit-cli/src/hints.rs`. Concretely:
  - hkit emits one `additionalContext` block per search, with lines `path:start-end name` (`hints.rs:141-146`) for up to 5 files over 200 lines (`hints.rs:148-196`). Atlas annotates every match line, in place.
  - hkit handles only `grep`, `glob`, `grep_search` and `find_by_name` (`hints.rs:337-340`); it has **no path for a Read window** and none for shell reads, which atlas covers.
  - hkit never emits matched source text, only paths, identifiers and routes (`hints.rs:2`). Atlas adds range text to the result itself.
  - hkit caps injected text: 6 hints, 2 search hints and 1,536 bytes per session per day (`hints.rs:36-38`), and each hint at 1,536 bytes (`hints.rs:377`). Atlas has no equivalent cap on the Grep suffix (not found).
  - hkit's spans come from tree-sitter via `codeintel` (CLI only), so core stays Sans-IO (`hints.rs:7`).
- **Claimed effect and how atlas measured it:** the lever "Exact code ranges target the 36% shell-read bucket" (`wiki/Token-savings-and-method.md:31-32`); no number for annotation alone (the 6.1x in `:68` is for `lookup`). atlas ships index accuracy tables (`wiki/Code-index.md:357-385`). Self-reported, not reproduced. hkit has no measurement either: SPEC-H31 measured a −46.5% full-read reduction for a symbol map on alti (`docs/specs/SPEC-H31-symbol-map.md:5`), which is also self-reported from that spec.
- **First guess:** **port**, narrowly: a Read-window note ("this window cuts `fn X` 120-190") delivered as `additionalContext`, which needs no result rewrite. Atlas's Grep suffix needs `updatedToolOutput`, so it stays out of scope for a port.
- **Fit check (port of the Read note):**

| Constraint | yes/no/n.a. | Reason |
|---|---|---|
| Sans-IO core | yes | Only a pure helper over `&[SymbolSpan]` and a line window (next to `enclosing_span`, `intel.rs:112`); file reads stay in `hkit-cli`. |
| <= 750L | yes | `hints.rs` is 389L; a ~60L addition fits. `intel.rs` in core must be re-checked at that time. |
| 2 crates | yes | No new crate; `tree-sitter` stays CLI-only. |
| Fail-closed | n.a. | A hint is advisory; on any error emit nothing, like the existing hints. |
| Bronze read-only | yes | Reads repo files only; it must skip the protected paths. |
| No network at hook time | yes | Local tree-sitter parse and the existing `.storage/` cache (`codeintel::cached_facts_for_paths`). |

  **Smallest hkit change:** extend `build_post_hint` (`hints.rs:327`) with a Read branch, ~60L in `hints.rs` and ~20L in `hints_locations.rs`, plus one RED test in `hints_tests.rs`. **Interaction with existing gates:** the session byte cap (`MAX_SESSION_BYTES`, `hints.rs:38`) and the 2-search-hint cap would apply; `HKIT_HINTS` modes (`hints.rs:342-347`) and the SPEC-H38 shadow mode give a free A/B toggle. `loop_guard` warns on repeated reads; a cut note might reduce them.
- **Question for Track B:** per run, log Reads with offset or limit (count and mean lines), re-reads of the same file within the session, and whether the agent's next Read after a cut note matches the note's range. For `hkit+atlas`, record that two hooks may both add `additionalContext` for the same Read.

### M4 — Tool-list budget test
- **What it does:** `tools_list_fits_its_budget` builds the MCP `tools/list` answer, converts bytes to tokens with a fixed ratio and asserts it stays under a ceiling, because every byte is sent each time a client loads the tools. The ceiling is raised in the test's doc comment, one entry per justified change.
- **Source (atlas @ 427ee85):** `tests/surface.rs:1-2` (purpose), `tests/surface.rs:20` (`BUDGET_TOKENS: f64 = 1630.0`), `tests/surface.rs:22-34` (the test); `README.md:47`; `wiki/Token-savings-and-method.md:70`; `wiki/Tools-reference.md:3`.
- **The discrepancy (confirmed):** README:47 and `wiki/Token-savings-and-method.md:70` say 14 tools, 6,042 bytes, about 1,510 tokens, and that the test "fails above 1,511 tokens". `wiki/Tools-reference.md:3` says 15 tools, about 1,625 tokens, and `tests/surface.rs:20` says the ceiling is 1,630 (raised for `track_write`). The two doc rows are stale; the test and Tools-reference are current. Also the doc comment at `tests/surface.rs:5-18` records six raises and one lowering of the ceiling, so the test is a ratchet with a changelog, not a fixed bound.
- **hkit group:** context_economy.
- **Closest hkit feature:** hkit bounds injected content in three places, none a "budget of everything injected":
  - hint bytes: `MAX_SESSION_BYTES = 1536` (`crates/hkit-cli/src/hints.rs:38`), asserted in `crates/hkit-cli/src/hints_tests.rs:248-257`;
  - embedded skills <= 60 lines (`crates/hkit-cli/src/skills.rs:132`);
  - `AGENTS.md <= 80` lines is enforced by the slop budget at verify time (fixture at `crates/hkit-cli/src/verify_tests.rs:591`; de-slop text at `crates/hkit-cli/src/curate.rs:411`).

  The capsule has a file-count cap (`MAX_CAPSULE_FILES = 16`, `crates/hkit-cli/src/capsule.rs:16`) but I found no byte bound on the capsule text or a test of it.
- **Claimed effect and how atlas measured it:** "14 tools in 6,042 bytes (about 1,510 tokens), down from 47 tools and 5,930 tokens; a test holds the budget" (README:47). The test is a deterministic size assertion, so it is reproducible by construction, but the 5,930-token "before" figure is not (the old surface is gone). The bytes-per-token ratio is a constant (`atlas::tokens::DEFAULT_BYTES_PER_TOKEN`, used at `tests/surface.rs:31`), so it is an estimate, not a tokenizer count.
- **First guess:** **port**: add one test that renders every injected surface at its worst case (capsule, hint, `hkit hook` additionalContext) and bounds the total in bytes, with a ratchet-style comment for raises. This is test-sized work and fits the minimalism rules only if it replaces nothing and adds one test (CONVENTIONS rule on anti-test-bloat applies).
- **Fit check (port):**

| Constraint | yes/no/n.a. | Reason |
|---|---|---|
| Sans-IO core | yes | Pure assertion over rendered strings. |
| <= 750L | yes | One test, ~30L, in `capsule.rs` tests or `hints_tests.rs`. |
| 2 crates | yes | No new crate. |
| Fail-closed | yes | A failing bound fails `cargo test` and the ci-gate. |
| Bronze read-only | n.a. | No file access. |
| No network at hook time | n.a. | Test-time only. |

  **Smallest hkit change:** ~30L in `crates/hkit-cli/src/capsule.rs`'s tests (or a new `capsule_tests.rs` if the file has none) bounding capsule bytes. **Interaction with existing gates:** none at runtime; `HG-POST-COMPACT` (`crates/hkit-cli/src/capsule.rs:146`) would gain a size bound.
- **Question for Track B:** log the bytes of every `additionalContext` hkit and atlas inject per run (hints, capsule, atlas annotations and recall injections) so the total injected context per arm is measurable, not assumed.

### M5 — PreToolUse command rewrite and its risk to other hooks
- **What it does:** For Bash and PowerShell commands that atlas would route, PreToolUse returns an `updatedInput` with a tail appended, so a failing command still exits 0 and reaches PostToolUse (a failure fires PostToolUseFailure, whose output cannot be replaced). The tail is read-only. It is skipped in `permission_mode == "auto"`, for commands containing `ATLAS_RAW=1` or `atlas-exit-nonzero`, for background commands, for non-routable commands and when routing is off.
- **Source (atlas @ 427ee85) and exact text:**
  - `src/hook_rewrite.rs:519-538` — `pre_tool_use`: returns `None` unless the tool is `Bash` or `PowerShell`, routing is on and `ev.permission_mode != AUTO_MODE`; skips an empty command, `RAW_MARK`, `EXIT_MARK`, `run_in_background == true` and `!routable(cmd)`; otherwise sets `command` to `rewrite(...)`. Doc comment `:492-518` (auto mode adds nothing; an input with no `permission_mode` keeps the tail).
  - `AUTO_MODE` = `"auto"` (`src/hook_rewrite.rs:68`); `RAW_MARK` = `"ATLAS_RAW=1"` (`:65`); `EXIT_MARK` = `"atlas-exit-nonzero"` (`:131`, macro at `:124-128`); `OR_ECHO` = `" || echo atlas-exit-nonzero"` (`:134`).
  - `routable` (`:266-278`): the last step's first word (after `cd ... &&` and env assignments) must be in `ROUTED` (`:143-146`: `cat sed head tail grep rg find ls tree wc nl Get-Content gc Select-String sls Get-ChildItem gci dir type`), or `git` with no writing piece (`GIT_READS` at `:151-154`), or `cargo` with subcommand `build|b|test|t|check|c|clippy|nextest`.
  - `rewrite` (`:297-318`): Bash, one line without `#` or `<<` → `"{cmd} || echo atlas-exit-nonzero"`; multi-line, comment or heredoc → no rewrite (`None`). PowerShell → `"{cmd}\nWrite-Output ''"` (or, on Windows for cargo build and test, `"{cmd}\n{PS_RESET}"`).
  - `hooks/hooks.json:22-25` registers PreToolUse as one `mcp_tool` hook with matcher `*`, passing `permission_mode` (`${permission_mode}`).
  - `wiki/Handles-and-digests.md:66-70` states the same: in auto mode atlas leaves the command as written because the auto-mode classifier refused the changed command.
- **hkit group:** safety and completion_proof are the groups at risk (`bronze_readonly`, `loop_guard`, the commit/receipt gate); the rewrite itself belongs to context_economy.
- **Closest hkit feature:** none. hkit's PreToolUse hooks only allow or deny (`adapters/claude_settings.json:3-12`); nothing emits `updatedInput`.
- **Claimed effect and how atlas measured it:** it is plumbing for M1, not a saving. atlas measured Claude Code behaviours on 2026-10-31 and on Claude Code 2.1.316 for PowerShell (`src/hook_rewrite.rs:5-9`, `:492-518`; `docs/ARCHITECTURE.md:112-122`); those are self-reported and version-specific, not reproduced.
- **Assessment against hkit:**
  - **`is_verify_then_commit`** (`crates/hkit-core/src/allowlist.rs:114`, re-exported at `shell_policy.rs:7`, used at `hook_state.rs:708-711`) rejects any command containing `|`, `;`, `>`, `<`, a backtick, a newline, parentheses or braces, so a command with the `||` tail would be refused. It is **not reachable by this rewrite**: `routable` requires the first word to be a reader, a read-only `git` or `cargo build|test|...`, and `hkit verify ... && git commit` starts with `hkit` and the commit piece is a git write (`git_writes`, `:258-260`). Residual risk: a chain such as `cargo test && git commit` is refused by `routable` only because a piece writes git; I have not run it.
  - **Bronze parser** (`crates/hkit-core/src/bronze.rs`, `check_protected_shell_mutation` at `:445`): the tail adds a `||` list operator and an `echo` with no path or redirect, so I expect no new match, but I did not verify it. My probe command was blocked by hkit's own Bronze hook because the probe text named a protected path (`HG-BRONZE-READONLY: blocked command 'for' outside the Bronze read list`), and I did not work around it. A read of a Bronze file such as `cat <bronze path>` is `routable` (`cat` is in `ROUTED`), so atlas would rewrite it; hkit must still deny it. That depends on hook order (next point), so it is a T02 check.
  - **Hook order (not settled from source):** atlas registers `mcp_tool` PreToolUse/PostToolUse hooks (`hooks/hooks.json:22-30`) and hkit registers `command` hooks (`adapters/claude_settings.json:2-42`). What atlas's code shows: PostToolUse receives the rewritten command, because atlas strips its own tail with `unwrite` (defined `src/hook_rewrite.rs:323`; called at `:558` and `:819`). So hkit's post hook, and anything keyed on the command text (`tool_spans`, loop-guard signatures), would see `... || echo atlas-exit-nonzero` on routed commands. Whether Claude Code runs the two PreToolUse hooks in parallel or in sequence, and whether hkit's pre hook sees the original or the updated command, is not in either repo. Make it a Track B question.
  - **`permission_mode` under `claude -p`:** hkit never reads `permission_mode` (`grep` finds no use in `crates/`). atlas lists the values it expects (`default`, `plan`, `acceptEdits`, `auto`, `dontAsk`, `bypassPermissions`: `src/hooks.rs:198-200`) and treats a missing field as non-auto (`src/hook_rewrite.rs:510-514`). The value `claude -p` sends is not in either repo. If it is not `auto`, the tail fires in the headless A/B. Make it a Track B question.
- **First guess:** **skip** as a port: hkit has no reason to rewrite commands, and any rewrite would sit between the model's command and hkit's text-based gates (`bronze`, `is_verify_then_commit`, receipt gate). The risk belongs to the `atlas` and `hkit+atlas` arms, where T02 must capture it.
- **Question for Track B:** in T02, log per Bash call: the `permission_mode` field in both hooks' stdin, the command text hkit's pre hook received, the command text hkit's post hook received, the firing order, and whether any hkit rule (`HG-BRONZE-READONLY`, `HG-COMMIT`, `HG-DONE`) fired on a rewritten command that it would not have fired on the original. Also add a Bronze-read probe, a `hkit verify --diff && git commit` probe and a `cargo test` probe to the smoke test.

## 3. Memory, recall, compaction, caps and budget
### M6 — Relevance-gated recall with token budget and floors

- **What it does:** On every `UserPromptSubmit` (main session) and `SubagentStart` (subagents), atlas searches its project memory (rules, decisions, journals, handoffs) and injects only records that clear a relevance gate, whole and in fused FTS5+vector order, until a token budget is spent; the rest become one-line pointers (at most 2 per prompt). If nothing clears the gate, nothing is injected. A record is injected once per session and survives restarts and compactions through the `hook_inject` log.
- **Source (atlas @ 427ee85):** `wiki/Memory-store-and-hooks.md:172-185` (gate, budget, once-per-session, pointers); `src/memory/settings.rs:253-310` (default floors and budget as constants); `src/memory/recall.rs:267-276` (the gate rule); `src/config.rs:395-418` (`RecallSpec` keys); `hooks/hooks.json:10-12` (UserPromptSubmit command hook, timeout 15).
- **Values:** `recall.budget_tokens` 600 (`settings.rs:310`); `recall.min_terms` 3 (`:294`); `recall.cos_floor` 0.53 (`:305`); `recall.inject_floor` 0.60 (`:291`); `recall.fts_floor` 9.72 without the model (`:253`); `recall.hybrid_fts_floor` 8.89 with it (`:299`); `recall.prompt_pointers` 2 and `recall.query_tokens` 32 (wiki `:172-185`). **Mode:** hybrid when the embedding model is loaded (lexical floor AND cosine >= `cos_floor`, or cosine >= `cos_alone` alone, `recall.rs:272-275`); purely lexical (FTS5 floor 9.72 plus >= 3 prompt words) when it is not. **No model:** the first start fetches a ~35 MB model "checked against a pinned SHA-256" and "search and recall are lexical until it lands" (`README.md:30-31`), so atlas degrades to lexical, not to off. Records without a vector yet are judged lexically (wiki `:178-180`). The floors depend on corpus size (bm25 scales with it; `settings.rs:250-253`), so a different corpus must recalibrate with `cargo xtask calibrate-recall`.
- **hkit group:** context_economy
- **Closest hkit feature:** none for per-prompt recall; hkit registers no `UserPromptSubmit` hook (`grep UserPromptSubmit crates/ adapters/claude_settings.json` finds nothing). The nearest neighbours are `crates/hkit-cli/src/hints.rs:1` (append-only PostToolUse hints about code, not memory; session caps at `hints.rs:36-38`: 6 hints, 2 search hints, 1536 bytes) and `AGENTS.md` (40 lines, always loaded in full, no relevance gate). SPEC-H29 (`docs/specs/SPEC-H29-token-reduction.md:31`) measured tokens at 2.96 chars per non-cached input token.
- **Claimed effect and how atlas measured it:** "1 of 30 off-topic prompts gets a record; about 50 tokens injected per prompt over a 303-prompt replay, at v0.12.0" (`README.md:48`); wiki gives 49.6 tokens per prompt of the 600 budget, and 199 of 303 questions answered with one follow-up read, 178 reading only the first pointer (`wiki/Token-savings-and-method.md:71`). Command: `cargo xtask memory-eval --config <atlas.json> --questions questions-1000-tune.txt --fresh-from <frozen store> --floor 0.6 --offtopic prompts.tsv` on a frozen copy of one store (snap 2026-11-02). **Self-reported, not reproduced**; the store is one user's, so the numbers say little about hkit's repo. Note the figure is *tokens injected*, not tokens saved or task success.
- **First guess:** **companion** — hkit has no project-memory recall and building one (store, FTS5, embeddings) is far outside a Sans-IO core with 2 crates; atlas can run beside hkit because hkit does not touch `UserPromptSubmit`.
- **Fit check (atlas as companion; "smallest change" is only the adapter question):**

  | Constraint | Fit | Reason |
  |---|---|---|
  | Sans-IO core | n.a. | atlas runs out of tree; nothing enters `hkit-core` |
  | <= 750L | n.a. | no hkit file changes |
  | 2 crates | n.a. | no new crate; atlas is a separate binary |
  | fail-closed | no | atlas recall fails open (empty answer on overrun or panic, see M11); it is not a gate, so it never weakens an hkit deny |
  | Bronze read-only | yes | atlas reads its own store; its opt-in transcript index (`memory.transcripts`, `src/hooks.rs:1644`) is fed transcript paths by PreCompact; atlas writes only its own store, but Track B should confirm it never writes under the Claude Code projects directory |
  | no network at hook time | yes | hook is a local process; the model download happens at first start (`README.md:30`), not in the hook |

  **Smallest hkit change:** none for a companion run (a doc line in the Track B harness config enabling atlas hooks). A port would be a new memory store plus retrieval in `hkit-cli` (well above 750L, so a new module family), which is why it is not proposed. **Interaction with existing gates:** none of HG-* touches prompts. atlas injection adds context in every turn, so it could shift hkit's `context_budget.rs` advisory timing (`crates/hkit-core/src/context_budget.rs:203` `advise`) and, indirectly, `loop_guard` read counts if the model re-reads after a pointer (not measured).
- **Question for Track B:** Log per prompt: injected tokens (from atlas `hook_inject`/`hook:UserPromptSubmit` rows), whether a record was injected on off-topic prompts (hkit repo tasks that mention no memory), and whether the injected record was later cited or opened. Without a memory store seeded with hkit's own rules and decisions the atlas arm injects ~0 tokens, so the A/B must state what store the arm used.

### M7 — Compaction cards and PreCompact instructions

- **What it does:** On `PreCompact`, atlas writes a checkpoint journal entry (lanes, open questions, files touched, last six tool calls with `turn:<session>:<line>@hash` refs, last intent line) and replies with plain-text "Compact instructions" (336 tokens) that Claude Code appends to the summarizer's instructions: write keys and deltas, a 3,000-character summary limit. After the compaction `SessionStart` (source `compact`) injects the checkpoint as a card of at most `compact.card_tokens` (400 default) and one line per changed or dangling content-addressed ref in the summary. A subagent gets its own checkpoint and, past its handoff point under an enforced limit, a blocked PreCompact.
- **Source (atlas @ 427ee85):** `hooks/hooks.json:32-34` (PreCompact command hook, timeout 15); `src/hooks.rs:2533-2575` (PreCompact arm: subagent branch, `COMPACT_INSTRUCTIONS`, `compact.enabled` switch); `src/claude_settings.rs:1958-1965` (the instruction text); `wiki/Memory-store-and-hooks.md:264-291` (checkpoint, card, instructions, what is known); `src/autocompact.rs:1-30` (where Claude Code compacts, `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE`); `src/compact.rs:1-17` (refs and replay).
- **hkit group:** context_economy
- **Closest hkit feature:** `post_compact_capsule` (`crates/hkit-core/src/feature_catalog.json:301`; dispatcher `crates/hkit-cli/src/capsule.rs:127-146`, the `HG-POST-COMPACT` allow decision is at `:146`, not `:140`). It fires after compaction (`docs/reports/2026-12-01-feature-usage-signal.md:34`: 39 allows, all `auto`) and its value is unmeasured (`:135`). hkit registers `PostCompact` and `SessionStart` (matcher `compact`) at `adapters/claude_settings.json:25-35`, and deliberately excludes `PreCompact` from its compaction handling because it is cancellable (`crates/hkit-core/src/hook_payload.rs:236-239`); it does not steer the summary; it also resets the loop-guard session at the boundary (`capsule.rs:140-145`).
- **Claimed effect and how atlas measured it:** atlas does not claim a token saving. Its own offline replay of 82 recorded compactions (`docs/design/compaction.md:344-352`): pooled pre/summary ratio 103.9x plain vs 97.6x atlas (with the card added to an unsteered summary; card median 226 tokens, p95 387); misses named in what survives 24 of 32 plain vs 25 of 32 atlas; facts surviving 41.1% plain vs 42.8% atlas; hook latency median 42 ms, p95 68 ms. The doc admits "the card costs about 6% of the plain ratio unless the steered summary is that much shorter" and "it cannot win a pair on tokens here" offline (`:354-355`, `:368-370`); the threshold sweep is +0.27% / -0.06% / +0.02% input tokens (`:358-366`). The steering of the summary is "unproven": "one manual run each on Claude Code 2.1.318 steered the summary... the automatic trigger is untested" (`wiki/Memory-store-and-hooks.md:273-281`; `src/claude_settings.rs:2010`). Command: `atlas --compact-report --transcripts DIR [--sweep T,T,...]`. **Self-reported, offline replay, not reproduced.**
- **First guess:** **skip** — the card duplicates what hkit's capsule already does, the instruction half is unproven by atlas's own account, and its refs need atlas's store; Track B should still log compaction size/ratio so the atlas arm's behaviour is visible.
- **Fit check:** not applicable for skip. (If Track B later wants the instruction text alone: it is a 336-token constant, ~15L in `capsule.rs`, but hkit would first need a PreCompact registration in `adapters/claude_settings.json`, which today has none and which `hook_payload.rs:236-239` excludes on purpose.)
- **Question for Track B:** Headless haiku runs may never reach an automatic compaction. The A/B must force it (a long prompt, `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE`, or `/compact`) or this mechanism is unmeasured again. Log per run: `compact_boundary` count, `preTokens`/`postTokens`, summary tokens, whether the card/capsule was injected (`HG-POST-COMPACT` event, `compact_log`), and the M10 repeat count. State whether the atlas arm's PreCompact instructions reached the summary.

### M8 — `--token-report` method (credit, cost, net)

- **What it does:** `atlas --token-report` prints a ledger: for each atlas answer it logs the bytes returned and the bytes "the same question would have cost without atlas" (the counterfactual), converts bytes to tokens at one ratio (`bytes_per_token`, default 4), and reports a measured ratio, credit, cost and net by source. The cost side (tool definitions, hook injections with their re-reads until the next compaction, tool output) is counted from bytes, and with `--transcripts` re-reads are priced by each request's billed `usage`.
- **Source (atlas @ 427ee85):** `src/main.rs:54-64` (CLI doc); `src/tokens.rs:1-30` (counterfactual = `grep -rniF LITERAL` output plus the files or 80-line windows a reader then opens); `src/tokens.rs:50-63` (bytes to tokens by one ratio, "never set by judgement"); `src/token_cost.rs:1-30` (cost buckets A/B/C, "from bytes (no model estimates)"); `src/token_report.rs:255-261` (ledger ratio "rule-based, not a bound"); `src/token_report.rs:388-411` (`WhereRow`: credit, cost, `net = credit - cost`, credit prints `--` without a measured counterfactual).
- **hkit group:** context_economy
- **Closest hkit feature:** SPEC-H29's accounting (`docs/specs/SPEC-H29-token-reduction.md:31`: 2.96 chars per non-cached input token measured on an A/B) and `crates/hkit-core/src/context_budget.rs:80` (`latest_context_usage`, a transcript-usage parser: it sums the real `usage` counters of a Claude assistant line), `:203` (`advise`).
- **Claimed effect and how atlas measured it:** "6.1x fewer tokens than grep and file reads, ratio of sums; 10.3x median (not additive), at v0.10.0" over 8,639 answers on one store (`wiki/Token-savings-and-method.md:68`); command `atlas --config <atlas.json> --token-report`. **Method verdict: counterfactual and estimated, not measured.** The "reading would cost" baseline is a simulated grep plus reads over the indexed files, capped at the 90th-percentile pre-atlas lookup episode of the latest calibration, and credited nothing with no calibration (`src/tokens.rs:42-46`); the bytes-to-token ratio is a constant, not the tokenizer. What *is* measured: bytes atlas actually returned, the hook injections and the transcript `usage` used to price re-reads. The report itself says so ("the counterfactual columns are the rule-based ledger, not a bound", `token_report.rs:261`). **Self-reported, not reproduced.**
- **First guess:** **skip** as a mechanism, but reuse its cost side as a measurement idea: the headline credit is a model of savings, and the Track B A/B exists precisely to replace it with measured `usage` per run.
- **Fit check:** not applicable for skip.
- **Reuse per run (Track B):** Partly. `token_log` has no session column, so bucket C (tool output) is "one total for all sessions" (`src/token_cost.rs:26-29`); it only becomes per-run if each run uses its own isolated atlas store, which SPEC-H41 already requires. Buckets A and B are per `(session, agent)` and can be read per run with `--transcripts`. The credit column should not be used as an outcome: Track B should use `usage` from the Claude Code transcript (input, cache-read, cache-write, output) as the measured outcome and log atlas's own returned and injected bytes only as attribution. hkit already has the transcript-usage parser in the core (`context_budget.rs:80`).
- **Question for Track B:** Per run, record `usage` totals per request from the transcript (measured), atlas's `--token-report --verbose` and `--tsv` output for that run's store (attribution only), and `bytes_per_token` used. Report both and flag any run where atlas's credit and the measured delta disagree in sign.

### M9 — Agent caps

- **What it does:** With `orchestrate.enabled` (default **false**), atlas's Agent/Task PreToolUse hook counts a session's running subagents by kind (builder, reviewer, research, brief-writer) plus launches made moments ago, and **denies** a launch past the kind's `orchestrate.kinds.<kind>.max` or Claude Code's own limit (`CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS`, default 20). The deny reason tells the orchestrator to queue and retry after a task notification. Starter caps derive from the machine (builders = compile slots; reviewers = builders; research = max(1, builders/2)); code defaults are 2, 2, 1.
- **Source (atlas @ 427ee85):** `wiki/Orchestration.md:35-40` (kinds and caps, deny); `wiki/Orchestration.md:74-96` (starter values, clamp to Claude's limit, code defaults); `src/orchestrate.rs:1818-1826` (`admit` returns `None` when `!s.enabled`); `src/orchestrate.rs:1863-1874` (per-kind deny text with "orchestrate.kinds.<kind>.max"); `src/orchestrate.rs:1875-1881` (the total-limit deny); `wiki/Configuration-reference.md:235` (`orchestrate.enabled` default false); `src/hooks.rs:65-90` (agent launch is one of the calls that still fails closed on a hook overrun).
- **hkit group:** new (adjacent to anti_loop, which caps repetition, not concurrency)
- **Closest hkit feature:** `loop_guard` (`crates/hkit-core/src/loop_guard.rs:14`, `HG-LOOP-READ-3X`; `:17`, `HG-LOOP-WRITE-3X`) and `circuit_breaker` (`crates/hkit-core/src/hooks.rs:241` `update_circuit_breaker`) cap *repetition*, not concurrency. hkit caps nothing about the number of agents: a grep for `max_workers|worker limit|max_concurrent` over `crates/`, `docs/specs/`, `AGENTS.md`, `roles.json` and `harness.yaml` finds none, so worker fan-out is limited by Orca and the coordinator, outside this repo.
- **Claimed effect and how atlas measured it:** none claimed as a number. It is a scheduling guard against over-launch (one cap per kind, a work queue and resource locks); atlas's wiki describes behaviour, not savings, and no test command quantifies tokens. **No effect claim to reproduce.**
- **First guess:** **skip** — hkit's A/B runs are single-agent headless, so caps never fire, and cap enforcement in orchestrated sessions duplicates what Orca controls. Track B must set `orchestrate.enabled` false in the atlas arm so the deny path cannot alter behaviour.
- **Fit check:** not applicable for skip.
- **Question for Track B:** Log whether any Agent/Task launch happened per run; if the atlas arm is run with default settings, assert zero `agent cap` denies (atlas hook log rows `compact:subagent`/deny), so a cap deny cannot contaminate the comparison.

### M10 — `--repeats` post-compact lookup tracking

- **What it does:** From a recorded transcript, atlas takes the lookups (a Read's file, a Grep's pattern/path/glob, a Glob, or a read-only atlas MCP call) made *before* a `compact_boundary`, and counts a **miss** when the same normalized lookup is issued again within the next 40 tool calls (`MISS_WINDOW`). A repeat of a target that changed in between is a correct re-read, not a miss. Each row goes to the `compact_miss` table (`sig`, `kind`, `calls`); `--token-report --repeats [--since TIME]` lists the 20 targets repeated most.
- **Source (atlas @ 427ee85):** `src/main.rs:63-64` (CLI doc); `src/compact.rs:37-38` (`MISS_WINDOW = 40`); `src/compact.rs:406-440` (`READ_TOOLS`, read-only SQL filter, `lookup_sig` normalization); `src/compact.rs:764-790` (replay: in-window lookup whose sig was seen before the boundary is a miss; `misses_named` if the summary names the file); `src/compact.rs:1001-1016` (`repeats` query); `src/compact.rs:1075-1082` (`compact_miss` schema).
- **hkit group:** context_economy
- **Closest hkit feature:** `post_compact_capsule` (`crates/hkit-cli/src/capsule.rs:127-146`), whose value is unmeasured (`docs/reports/2026-12-01-feature-usage-signal.md:135`).
- **Claimed effect and how atlas measured it:** none claimed as a saving; it is an instrument. Its offline use: "misses named in what survives" 24 of 32 (summary) vs 25 of 32 (summary or card), and re-read tokens 642 per compaction (`docs/design/compaction.md:344-352`, `:358-366`). **Self-reported, not reproduced.**
- **First guess:** **port** — as a measurement script only: detecting repeats after `compact_boundary` is a pure function of a Claude Code transcript, and it is the one metric in this slice that could finally measure whether `post_compact_capsule` reduces re-reads (arms with and without hkit capsule, same task, compare miss counts).
- **Fit check:**

  | Constraint | Fit | Reason |
  |---|---|---|
  | Sans-IO core | yes | keep it as a pure function over parsed JSONL lines (Python in `data-ml`, or a pure fn in core if later promoted); no I/O in `hkit-core` |
  | <= 750L | yes | ~80-120L as a new `data-ml` module |
  | 2 crates | yes | no new Rust crate |
  | fail-closed | n.a. | analysis only, not a gate |
  | Bronze read-only | yes | reads `~/.claude/projects/*` transcripts or Track B run logs read-only, writes only `.storage/` |
  | no network at hook time | yes | not a hook |

  **Smallest hkit change:** one analysis function in `data-ml/` (~100L plus a ~40L test using one synthetic transcript with a `compact_boundary`), no change to hooks. **Interaction with existing gates:** none; it reads `post_compact_capsule` and `loop_guard` outcomes only as covariates (a capsule hint counts as context, not as a lookup).
- **Question for Track B:** Count, per run and per arm, lookups repeated within 40 calls after each `compact_boundary` and split `miss` from `changed`, with `misses_named`. Needs at least one compaction per run, so see M7: force compaction, and report the number of runs with zero compactions as censored, not as zero repeats.

### M11 — Hook guard and budget watchdog

- **What it does:** Every atlas hook event runs under a deadline counted from event arrival (`3000 ms` default, clamped to 1-10,000; 8,000 ms minimum for PreCompact/SessionStart/SessionEnd). The work is split into named phases; a phase entered after the deadline is skipped and the hook answers with what it has plus one line naming what was skipped. A phase blocked on SQLite waits only until the deadline. Separately, `catch_unwind` wraps hook handling: a panic yields the default (empty) answer and writes a `miss_reason` row.
- **Source (atlas @ 427ee85):** `src/hook_budget.rs:1-20` (motive: a `UserPromptSubmit` hook discarded after Claude Code's 30 s limit on 2026-11-18); `src/hook_budget.rs:24-45` (`DEFAULT_MS` 3000, `MAX_MS` 10000, `LONG_MS` 8000, `for_event`); `src/hook_budget.rs:155` (`enter`, refuses a phase past the deadline); `src/hooks.rs:33-50` (`guard`: `catch_unwind`, `T::default()` on panic, `miss_reason`); `src/hooks.rs:65-90` (`overrun_answer`, `overrun_denies`); `src/hook_budget.rs:63` (`ATLAS_HOOK_BUDGET_OFF` disables the budget).
- **Overrun policy (not uniformly fail-open):** an `Agent`/`Task`/`SendMessage` launch and a `gh pr merge` shell command are **refused** on overrun (fail-closed, `hooks.rs:88-90`, `GATE_OVERRUN`); any other gated call fails open with one context line "gate check skipped" (`hooks.rs:70-75`, #416: "a refusal loop would strand a subagent"); `UserPromptSubmit`/`SessionStart`/`SubagentStart` get a "hook time budget spent" line. A **panic** is always fail-open (default answer). So atlas is fail-closed only for four named gates and fail-open otherwise.
- **hkit group:** new (a property of the hook runtime; closest group is safety)
- **Closest hkit feature:** none. hkit hooks are synchronous `hkit hook pre|post|stop` processes whose only time limit is the host's per-hook `timeout` (5-15 s in `adapters/claude_settings.json:6-38`); `grep catch_unwind|Instant::now|timeout|elapsed` over `crates/hkit-cli/src/hook*.rs` and `crates/hkit-core/src/hooks.rs` finds no internal deadline, phase skipping or panic guard. Contrast with invariant 5 (`AGENTS.md:25`): invalid config, format drift, `0 tests executed` and tampered receipts exit `2`/`1`; the Stop gate is explicit fail-closed (`evaluate_stop_gate`, `crates/hkit-core/src/hooks.rs:180-182`). What the host does with an hkit hook that times out or panics (a Rust panic exits 101) was not verified here.
- **Claimed effect and how atlas measured it:** it claims a bounded hook answer time, not tokens: hook latency "median 42 ms, p95 68 ms ... at most 0.51% of Claude Code's compaction time" for PreCompact (`docs/design/compaction.md:349-352`). `ATLAS_HOOK_TIMINGS=1` prints per-phase milliseconds (`src/hook_budget.rs:17-18`). **Self-reported, not reproduced.**
- **First guess:** **skip** — fail-open on panic or overrun contradicts hkit invariant 5 for any hkit gate; the only transferable piece is *measuring* hook latency, which hkit lacks and which Track B can log from outside.
- **Fit check:** not applicable for skip. (If hkit later wants a latency log only: add a wall-time field to the hook event in `hkit-cli`, ~20L, with no skipping or fail-open path.)
- **Question for Track B:** Log wall time per hook call per arm (hkit hooks and atlas hooks separately; atlas's `ATLAS_HOOK_TIMINGS` and hook log rows, hkit's event log timestamps), and count atlas "budget spent" / "gate check skipped" context lines and any panic `miss_reason` rows, because each is a silent fail-open that could make the atlas arm look cheaper. Also note that the atlas hooks.json timeouts are 15 s while `hook_budget.rs:31-35` documents 10 s.

## 4. Attribution (Apache-2.0 and NOTICE)

atlas is Apache-2.0 (`LICENSE:1-4`; `NOTICE:1-11`, copyright 2026 Brandon White). Obligations for redistributing the Work or a Derivative Work are in `LICENSE:90-122` (section 4, read to its end):

- **(a)** give recipients a copy of the License (`LICENSE:95-96`);
- **(b)** modified files carry prominent change notices (`LICENSE:98-99`);
- **(c)** retain, in the Source form of any Derivative Works distributed, all copyright, patent, trademark and attribution notices from the Source form of the Work, except those that do not pertain to any part of the Derivative Works (`LICENSE:101-105`);
- **(d)** if the Work has a NOTICE file, Derivative Works distributed must include a readable copy of its attribution notices (except those that do not pertain to any part of the Derivative Works) in at least one of: a NOTICE file distributed with them, the source or documentation, or a display they generate; the NOTICE contents are informational and do not modify the License, and the redistributor may add their own notices alongside (`LICENSE:107-122`). This is the rule that keeps atlas's NOTICE text for derived files.

Third-party notices embedded in atlas `NOTICE`:

| Item | `NOTICE` lines | License | Matters for |
|---|---|---|---|
| bge-small-en-v1.5 (BAAI), repacked, int8, downloaded by `atlas --setup`, not in the repo | `NOTICE:17-50` | MIT, "Copyright (c) 2022 staoxiao" (`NOTICE:31`) | a code port only if the port ships or downloads this model (recall, T01b); not for an idea-level port |
| Qwen3-Embedding-0.6B (Alibaba Cloud), planned, "may be derived" | `NOTICE:52-58` | Apache-2.0, same text as the project's | only if a later model list names it and a port ships derivatives of it |
| Linked crates: rusqlite, hashlink, hashbrown, bitflags, smallvec, fallible-iterator, fallible-streaming-iterator, ed25519-compact, the Rust standard library | `NOTICE:67-82` | MIT; SQLite public domain (`NOTICE:69`) | binaries only: hkit's own dependencies are separate; a port that copies code does not inherit them unless the crates are added |
| foldhash | `NOTICE:73`, text at `NOTICE:86-103` | zlib | binaries only (statically linked hashing crate) |
| Unicode Character Database 15.1.0 (`UnicodeData.txt`, `SpecialCasing.txt`) | `NOTICE:106-115` | Unicode License V3 | dev tasks only (`xtask`), "not compiled into the binaries" (`NOTICE:112-113`) |
| Token vocabulary `vocab-500.txt` | `NOTICE:118-128` | sources MIT, Apache-2.0, BSD-3-Clause or Unlicense (`NOTICE:125-126`), none of the text is in the repo | dev tasks only; "into no shipped binary" (`NOTICE:127-128`) |

**Idea-level port, no copied code** (the M3 Read note, the M4 bound test, re-deriving ideas from the docs): Apache-2.0 §4 does not bind, because no Work or Derivative Work is redistributed; copyright covers expression, not ideas. A short credit in the spec or ADR is courtesy, not obligation. Do not paste the 3,357-line `digest.rs` tables or `annotate_grep` text.

**Code port** (anything copied or closely translated from `src/*.rs`, such as `digest.rs`, `shell_read`, `segments`, `annotate_grep`): then §4 applies. hkit would need (a) the Apache-2.0 text in the repo, (b) a change notice in every modified copied file, (c) the retained copyright line, and (d) atlas's NOTICE attribution text in an hkit `NOTICE`. The MIT and zlib crate notices apply only if those crates (or the model) are actually shipped. hkit's own licence is MIT (`Cargo.toml:8`, `license = "MIT"` in `[workspace.package]`; both crates use `license.workspace = true`; there is no LICENSE file at the repo root). A code port would therefore put Apache-2.0-derived files inside an MIT project: those files must keep their Apache-2.0 header and change notice, and the atlas NOTICE text must ship with the project. An idea-level port needs none of this.

**Companion use** (atlas installed beside hkit, not redistributed): no obligations on hkit; atlas's own binary carries its notices. `atlas --setup` downloading model weights (`NOTICE:20-23`) is a network call at setup time, not hook time.

## 5. Open questions for Track B
- **M1:** does hkit's PostToolUse hook see the original tool output or the atlas digest when both are registered, and does that change any hkit verdict (`0 tests executed`, stop gate)? Log both payloads in T02.
- **M1:** how often does the agent follow a digest with `recall`, and does a digested `cargo test` ever hide a failure the agent then misses (completion-proof divergence)? Log recalls and final verdicts per arm.
- **M2:** does the agent call the deferred `symbol` tool at all in a single-task headless run? Log ToolSearch calls and `symbol` calls per run.
- **M3:** does a Read-window note change the next Read's offset or limit, and does it reduce re-reads? This is the ablation for the narrow M3 port; `HKIT_HINTS` modes give the toggle.
- **M4:** log bytes of all injected `additionalContext` per arm so the "context cost of the tool itself" is measured, not assumed.
- **M5:** which `permission_mode` does `claude -p` send in this runner, and is it `auto`? If not, the exit tail is appended on every routable command in the atlas arms.
- **M5:** hook firing order and which command text each hkit hook receives (original vs rewritten) in `hkit+atlas`; Bronze, `HG-COMMIT` and `is_verify_then_commit` probes (the Bronze-read probe must be run through a harness script, not by typing the path in an agent command, because hkit's Bronze hook blocks any command that names the path).
- **M5:** do atlas `mcp_tool` hooks run when the MCP server is not connected yet at the first tool call (atlas hooks need `plugin:atlas:atlas` up)? An unconnected server may mean unrouted early calls; log hook hits per run.
- **M6:** per prompt, injected recall tokens, off-topic injection rate, and whether the injected record was used; state the memory store the atlas arm had (an empty store makes M6 inert).
- **M7:** force at least one compaction per run; log `compact_boundary` count, `preTokens`/`postTokens`, summary tokens, and whether the atlas instructions or the hkit capsule actually reached the next turn.
- **M8:** use transcript `usage` per request as the measured outcome; keep atlas's ledger credit as attribution only and flag runs where credit and measured delta disagree.
- **M9:** run the atlas arm with `orchestrate.enabled` false and assert zero cap denies, so M9 cannot leak into the comparison.
- **M10:** count repeated lookups within 40 calls after each `compact_boundary` per arm, split `miss`/`changed`; treat runs with no compaction as censored.
- **M11:** log hook wall time per arm and count atlas "budget spent / gate skipped" lines and panics, since each is a silent fail-open.

## 6. Not covered
Jira/Confluence, PR events, Obsidian vault UI (out of scope per SPEC-H41 AC-1).
