# atlas idea map (SPEC-H41 T01)

- **Date:** 2026-12-01
- **Spec:** SPEC-H41, AC-1 + AC-2 (Track A, read-only)
- **atlas:** github.com/bloodfeast/atlas tag `v0.13.0`, commit `427ee853892b432cb2b1db11b837a6b05a9a620a`, Apache-2.0; read from a shallow clone, never built, installed or run
- **Citation convention:** atlas citations are `path:line` relative to the atlas repo root at that commit; hkit citations are relative to this repo
- **Model used:** claude-sonnet-5-5 (T01a, M1-M5 and §4)

## 1. Summary
| # | mechanism | hkit group | closest hkit feature | first guess |
|---|---|---|---|---|
| M1 | Handles and digests for large tool output | context_economy | none (`hints.rs` only appends `additionalContext`; hkit never rewrites a tool result) | companion |
| M2 | Exact-range code reads (`symbol` tool, code index) | context_economy | none for the tool; `hkit intel --file` prints `path:line [kind] signature` (`docs/specs/SPEC-H31-symbol-map.md:37`) | skip as a port; companion only |
| M3 | Small-read symbol/cut annotations | context_economy | `crates/hkit-cli/src/hints.rs:141-146` (search hint `path:start-end name`) | port (Read cut-item note via `additionalContext` only) |
| M4 | Tool-list budget test | context_economy | `hints_tests.rs:255` (hint byte cap), `skills.rs:132` (skill <= 60 lines) | port (a bound test per injected surface) |
| M5 | PreToolUse command rewrite (exit tail) | safety / completion_proof interaction | none; hkit pre hooks only allow or deny | skip the rewrite; it is the main risk of the atlas arms |
| M6 | Relevance-gated recall (budget + floors) | TBD (T01b) | TBD (T01b) | TBD (T01b) |
| M7 | Compaction cards + PreCompact instructions | TBD (T01b) | TBD (T01b) | TBD (T01b) |
| M8 | `--token-report` method | TBD (T01b) | TBD (T01b) | TBD (T01b) |
| M9 | Agent caps | TBD (T01b) | TBD (T01b) | TBD (T01b) |
| M10 | `--repeats` post-compact lookup tracking | TBD (T01b) | TBD (T01b) | TBD (T01b) |
| M11 | Hook guard + budget watchdog | TBD (T01b) | TBD (T01b) | TBD (T01b) |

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
- **Fit check:** not applicable for a port (skip). For the companion arm: atlas starts `rust-analyzer` and other indexers as child processes, and ranges only become useful through M3's hooks or an explicit `symbol` call.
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

  **Smallest hkit change:** ~30L in `crates/hkit-cli/src/capsule.rs`'s tests (or a new `capsule_tests.rs` if the file has none) bounding capsule bytes. **Interaction with existing gates:** none at runtime; `HG-POST-COMPACT` (`capsule.rs:140`) would gain a size bound.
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
<!-- T01b:mechanisms -->

## 4. Attribution (Apache-2.0 and NOTICE)

atlas is Apache-2.0 (`LICENSE:1-4`; `NOTICE:1-11`, copyright 2026 Brandon White). Obligations for redistributing the Work or a Derivative Work are in `LICENSE:90-` (section 4), of which I read (a) and (b) in full:

- **(a)** give recipients a copy of the License (`LICENSE:95-96`);
- **(b)** modified files carry prominent change notices (`LICENSE:98-99`);
- **(c)** keep copyright, patent, trademark and attribution notices from the source form of the Work in the Derivative Works (not read to the end of that clause; standard Apache-2.0 text);
- **(d)** if the Work has a NOTICE file, the Derivative Works' distribution must carry a readable copy of the attribution notices in it, in a NOTICE file, in the docs or in a display the Derivative Works generate. This keeps the NOTICE text for derived files; the NOTICE contents may be added to but must not modify the License.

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

**Code port** (anything copied or closely translated from `src/*.rs`, such as `digest.rs`, `shell_read`, `segments`, `annotate_grep`): then §4 applies. hkit would need (a) the Apache-2.0 text in the repo, (b) a change notice in every modified copied file, (c) the retained copyright line, and (d) atlas's NOTICE attribution text in an hkit `NOTICE`. The MIT and zlib crate notices apply only if those crates (or the model) are actually shipped. A code port is also licence-mixing: hkit's own licence is not stated in the files I read (not checked), which a port must reconcile.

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
<!-- T01b:track-b-questions -->

## 6. Not covered
Jira/Confluence, PR events, Obsidian vault UI (out of scope per SPEC-H41 AC-1).
