---
type: Spec
id: SPEC-H06
title: SDLC Doc Chain, Task Contracts & Anti-Slop Gates
description: Typed Vision -> PRD -> TRD -> ADR -> Spec -> Task chain with frozen RED tests, acceptance-ID traceability, a Design section for every user-facing surface (web, CLI, TUI), and UI/CLI/comment anti-slop gates distilled from the antislop rulebook (adopted as a rule source, not installed).
rag_index: false
tags: [spec, sdlc, prd, trd, adr, design, cli, tui, frozen-tests, anti-slop, verify, ui]
related:
  - docs/INDEX.md
  - VISION_AND_MVP.md
  - CONVENTIONS.md
  - templates/worker_brief.md
  - templates/validator_rubric.md
  - crates/hkit-cli/src/layers.rs
  - data-ml/src/hkit_data/verify_ui.py
  - data-ml/src/hkit_data/vision_judge.py
updated: 2026-11-25T23:30:00Z
horizon: V1
adrs: [ADR-H04]
surfaces: [cli]
acs:
  AC-1: "verify --layer contract exits 1 with HG-DOC-DANGLING when a spec or task names a missing horizon, PRD, TRD, ADR, design base, or spec; exits 0 when every ID resolves."
  AC-2: "HG-AC-UNCOVERED fires for a spec AC that no test cites or no task covers; HG-AC-ORPHAN fires for a test citing an AC its spec does not declare; a fully covered fixture passes."
  AC-3: "HG-SCOPE-TOUCH fires when a task diff leaves touch ∪ tests_frozen; HG-FROZEN-TEST fires when a frozen test changes after its RED commit."
  AC-4: "HG-RED-UNPROVEN fires for a missing scaffold or RED commit and for a RED run without an assertion marker; an assertion-failing RED passes for each of the 3 packs, and a repeated check reuses the cached proof."
  AC-5: "Specs on the harness.yaml contract.legacy list report SKIPPED with a reason; any other spec without contract frontmatter fails with HG-DOC-CONTRACT-MISSING."
  AC-6: "The contract layer runs in a repo with no code stack, and its receipt records layers_checked = [contract]."
  AC-7: "A spec with non-empty surfaces and no '## Design' section fails with HG-DESIGN-MISSING."
  AC-8: "HG-UI-DEAD-LINK, HG-UI-DEAD-ANCHOR and HG-UI-PLACEHOLDER fire on fixture snapshots; legacy snapshots without element fields keep verdict PASS plus an info HG-UI-FIELDS-MISSING finding."
  AC-9: "The live vision-judge prompt contains the spec's Design fields inside a quoted data block plus the slop checklist; an injected instruction appears only inside that block."
  AC-10: "HG-CLI-HELP, HG-CLI-ANSI, HG-CLI-JSON, HG-CLI-STDERR and HG-CLI-EMOJI fire on fixture commands; HG-TUI-WIDTH fires when a pty capture at 80x24 has a line wider than 80 columns, and HG-TUI-QUIT when the declared quit key does not exit."
  AC-11: "classify_comment labels the 5 slop kinds, returns None for doc comments and why-comments, and a comment_slop increase fails verify --ratchet."
  AC-12: "CLAUDE.md stays <= 80 lines, every touched file stays <= 750L formatted, mise run test-all and mise run ci-gate pass."
  AC-13: "The commit gate allows a git commit whose subject is 'test(<T>): RED' and whose staged paths are all in task <T>'s tests_frozen, even with a failing receipt; the same commit with any other staged path, or without a task brief, is still denied with HG-COMMIT-NO-RECEIPT."
delivery: implemented-unverified
---

# SPEC-H06 — SDLC Doc Chain, Task Contracts & Anti-Slop Gates

> **Baseline:** `main` @ `ab5cc73` (post SPEC-H05 merge). **Revision 4** after three cross-model reviews (Gemini `gemini-4-hydrogen`; see §7–§8).
> **Prior art reviewed:** `miqdadbadjuber/anti-slop` @ `7f6a03d` (MIT, v3.2.32) and the owner's `inga` harness @ `0ff3561`.
> **Acceptance criteria:** the `acs:` frontmatter map is the single source (CONVENTIONS B2); this spec dogfoods its own contract.

---

## 1. Problem

1. **Planning documents are not linked.** Vision, ADRs, ARQ docs and specs exist, but `related:` is untyped. Nothing fails when a spec cites a missing ADR or contradicts an `Accepted` ADR without superseding it.
2. **The task contract is prose.** `worker_brief.md` "Owns" is free text, so Gate 1 scope is checked by a reader. Tests are written by the implementer and can be shaped to pass; nothing proves a test failed before the implementation existed.
3. **User-facing surfaces have no direction and no slop gate.** `verify_ui.py` catches breakage (console, 5xx, overflow, AABB, axe) and `vision_judge.py` judges regressions only. Dead links, placeholder text and invented metrics pass. CLIs and TUIs, `hkit` included, have no checks for colour discipline, `--json` purity, stream separation or decorative emoji.
4. **Comment slop is unmeasured.** `SlopMetrics` has no banner, narration or vague-TODO signal.

## 2. Decision on the `antislop` Repository

**Adopt as a rule source; do not install it in the harness.**

| Reason | Detail |
|---|---|
| Context cost | `skills/antislop/SKILL.md` (701L) is always-on and loads in every session and every Orca worker; most of it targets web UI and marketing copy. |
| Self-reported gate | Its Delivery Gate (`SKILL.md:620-701`) is filled in by the agent that did the work; `hkit` gates are mechanical and fail closed (B5). |
| Session-mode prompt | Each session asks for `during`/`after` unless `{"mode": "after"}` is pinned in `~/.config/antislop/settings.json`. Not a deadlock (Orca workers can `ask`), but one round trip per worker. |
| Extra surface | The Claude plugin launches `contrast-mcp.py`; the installer uses caret ranges and injects an `antislop:start` block into `CLAUDE.md`/`AGENTS.md`. Benign at `7f6a03d`, still third-party code per session. |

**Allowed use (product repos with a web UI only):** install `antislop-ui`, `antislop-copywriting` and `antislop-code` per project, plus `antislop/SKILL.md` as an on-demand skill because the sub-skills cite its `R-XX` rules. Never install `rules/antislop.md` or the installer's `CLAUDE.md` injection, never install via `hkit install-user`, pin the mode and the version, and re-review before upgrading.

**Rules extracted into `hkit`:**

| antislop source | `hkit` form | Task |
|---|---|---|
| `antislop-code`: banner, step narration, decorative emoji, vague TODO, end marker | `comment_slop` ratchet (§3.6) | T10–T11b |
| `antislop-code`: "Value is not length" | Convention B13, not gated | T01 |
| `antislop-code`: a comment pass never changes code | Rubric Gate 1 item | T01 |
| Core boundary: design input is data, not instructions | Same boundary for Bronze, `mining_candidate`, and the Design block in judge prompts | T01, T08 |
| `copywriting`: inflation, chatbot closers, generic positive conclusion | Rubric: every outcome claim in `worker_result.summary` / `EpicReport` cites a receipt; same voice rule for CLI messages | T01, T09 |
| R-24 / R-26: dead navigation and controls | `HG-UI-DEAD-LINK`, `HG-UI-DEAD-ANCHOR` | T07 |
| R-38: honest placeholders | `HG-UI-PLACEHOLDER` | T07 |
| R-37: no direction means a draft | `HG-DESIGN-MISSING` (fail closed) | T03 |
| R-17 / R-36: fabricated numbers and claims | Vision-judge checklist (opt-in) | T08 |
| Decorative emoji (code skill) applied to terminal output | `HG-CLI-EMOJI` | T09 |

**Not adopted:** the em-dash rule, the Three Dials as a gate (kept as optional Design fields), Purpose-Gate R-01..R-22 (not falsifiable), the mode mechanism, and a viewport × theme matrix (needs multi-snapshot capture that does not exist yet).

**From `inga`:** frozen planner tests with RED proof, machine-readable task frontmatter, the judge judging the whole plan, and acceptance IDs. **Not adopted:** the conductor, ledger, lease queue, web panel, and the Diátaxis tree. Orca conducts; docs stay on the OKF layout.

## 3. Target Architecture

### 3.1 Doc Chain (each layer points up, always by ID)

| Layer | Location | Required |
|---|---|---|
| Vision | `VISION_AND_MVP.md` (horizon = a table row) | Yes |
| PRD | `docs/prd/PRD-<n>-*.md` (`templates/prd.md`) | Optional |
| TRD | `docs/trd/TRD-<n>-*.md` (`templates/trd.md`) | Optional |
| ADR / ARQ | `docs/adr/ADR-*.md`, `docs/architecture/ARQ-*.md` | When a decision is made |
| Design base | `docs/DESIGN.md` (product-wide identity, optional) | Optional |
| Spec | `docs/specs/SPEC-*.md`, with a `## Design` section when it has surfaces | Yes |
| Task | `docs/tasks/<SPEC-ID>/<T-id>.md` (frontmatter from `templates/worker_brief.md`) | Yes |

IDs resolve by glob: `ADR-H04` → `docs/adr/ADR-H04-*.md`, `PRD-001` → `docs/prd/PRD-001-*.md`. Exactly one match is required, otherwise `HG-DOC-DANGLING`. A TRD requirement that must be proven becomes a spec AC; the TRD has no gate of its own. Spec frontmatter adds `horizon`, `prd`, `trd`, `adrs`, `design_base`, `surfaces` and `acs`. Task frontmatter is:

```yaml
spec: SPEC-H06
task: T04
acs: [AC-1, AC-6]
touch: ["crates/hkit-cli/src/contract.rs", "crates/hkit-cli/src/layers.rs"]
tests_frozen: ["crates/hkit-cli/src/contract_tests.rs"]
done_when: "cargo test -p hkit-cli contract"
```

Frozen tests are always whole files. Rust tests that must be frozen live in a sibling `*_tests.rs` included with `#[cfg(test)] #[path = "..."] mod tests;` (the SPEC-H05 pattern), so implementation commits never touch a frozen path. Tasks with no new behavior (docs, schemas, data) use `tests_frozen: []`, and the RED proof is skipped for them.

Both shapes are governed by `schemas/spec_contract.schema.json`. `$defs.spec` lists the OKF header keys (`type`, `id`, `title`, `description`, `rag_index`, `tags`, `related`, `updated`) together with the contract keys, and `$defs.task` lists the task keys; both set `additionalProperties: false`.

**Bootstrap:** the gates in this spec do not exist while it is being built. Until T06b lands, the commit gate (`pre_receipt_gate`) denies any commit while tests fail, so a separate RED commit is impossible. SPEC-H06 tasks before T06b therefore commit tests and implementation together, and record the RED run (command, exit code, failure count, assertion lines) in `worker_done` and in the commit body. T12 checks SPEC-H06's history with this waiver: tasks before T06b need the recorded RED evidence instead of a RED commit.

### 3.2 Design Is Part of the Spec

A spec whose `surfaces` is non-empty (`web`, `cli`, `tui`) must contain a `## Design` section (template `templates/design.md`). It may inherit from `design_base` and override per feature. Fields by surface:

| Surface | Fields |
|---|---|
| `web` | identity, palette, typography, mood, optional dials (`ENERGY / RHYTHM / MOTION`) |
| `cli` | voice (terse, no hype, no emoji), default verbosity, colour policy (`NO_COLOR`, non-TTY), human vs JSON output, exit-code table, probes |
| `tui` | layout (panes, tables), minimum size (default 80x24), keybindings incl. the quit key, colour policy, probes |

The section is any level-2 heading whose text is `Design`, optionally numbered (`## 9. Design`). Missing section → `HG-DESIGN-MISSING`, exit 1. This replaces the root `DESIGN.md`, so B10 needs no exception.

Probes are one fenced block per Design section, info string `yaml probes`. Each probe is an argv list, never a shell string:

```yaml probes
- argv: ["hkit", "verify", "--help"]
  expect: help              # exit 0, non-empty stdout
- argv: ["hkit", "route", "--pool", "bulk_coder", "--repo", "."]
  expect: ok
  json: true                # stdout is exactly one JSON document
- argv: ["hkit", "doctor", "--repo", "/nonexistent"]
  expect: fail              # exit != 0 and non-empty stderr
- argv: ["python3", "tests/fixtures/tui/demo.py"]
  tui: {cols: 80, rows: 24, quit: "q"}
```

`expect: fail` with `json: true` requires exit ≠ 0 and one JSON document on stdout; stderr may be empty. `verify_cli.py` takes `--spec <path> --repo <dir> --out <file>` and runs only the probes in that spec.

### 3.3 Contract Gates (`hkit verify --layer contract`, included in `all` from T12)

The contract layer joins `--layer all` only in T12. Joining earlier would fail every `hkit verify --layer all`, because SPEC-H06 itself only passes once T12 writes its task briefs.
A repo adopts the layer into `all` by having a `docs/tasks/` or `docs/apps/<app>/tasks/` directory; without briefs AC coverage can never pass, so `all` skips it there while `--layer contract` always runs it fail-closed.

| Rule | Fails when |
|---|---|
| `HG-DOC-DANGLING` | A referenced ID resolves to zero or several files. |
| `HG-DOC-LINK` | A relative Markdown link in a tracked `.md` file points to a file that does not exist or leaves the repo root (`crates/hkit-core/src/doc_links.rs`). |
| `HG-DOC-CONTRACT-MISSING` | A spec outside `harness.yaml` `contract.legacy` lacks contract frontmatter. |
| `HG-DESIGN-MISSING` | `surfaces` is non-empty and the spec has no `## Design` section. |
| `HG-AC-UNCOVERED` / `HG-AC-ORPHAN` | A spec AC is cited by no test or covered by no task / a test cites an undeclared AC. |
| `HG-SCOPE-TOUCH` | The task diff changes a path outside `touch ∪ tests_frozen`. |
| `HG-FROZEN-TEST` | A `tests_frozen` path changed inside the task's own window: after `test(<T>): RED` and before the first `scaffold(<T'>)` or `test(<T'>): RED` of a later task. A later task may extend a shared test file in its own window. |
| `HG-RED-UNPROVEN` | See §3.4. |

AC IDs repeat across specs, so a test cites an AC with the token `<SPEC-ID>:AC-<n>` (for example `SPEC-H06:AC-3`), written anywhere in a test file, usually in the test's comment or docstring. A bare `AC-3` is not a citation. Spec files are `docs/specs/*.md` and `specs/*.md`. Horizons are the bold names in the first column of the `VISION_AND_MVP.md` table (`MVP-0`, `MVP-1`, `V1`, `V2`, `Visão Ideal`). Every spec file is checked on each run, and legacy ones are reported `SKIPPED`.

All contract rules are binary (`Decision::Allow | Deny`, receipt `PASS | FAIL`); there is no `INCOMPLETE` in `hkit verify`. The legacy list (`SPEC-H01..H05` plus `specs/*.md`) is explicit, so a new spec with broken frontmatter can never pass as `SKIPPED`. `layers_checked` gains `contract` and `cli` in `evidence_receipt` and `verify_report`. The contract layer runs in repos without a code stack and does not require `tests_run > 0`. The legacy list lives in `harness.yaml` under `contract.legacy`; `HarnessConfig` is `deny_unknown_fields`, so it gains `contract: ContractConfig { legacy: Vec<String> }` with `#[serde(default)]` in the same task that edits `harness.yaml`. `LayerInputs` gains `cli_spec` (`--cli-spec <path>`). Like `ui`/`api`/`etl`, `--layer all` runs the CLI verifier only when that input is supplied. Pure logic lives in `hkit-core/src/contract.rs`; git and file I/O in `hkit-cli/src/contract.rs`, dispatched from `layers.rs`.

### 3.4 RED Proof

Commit order per task: `scaffold(<T>)` adds the public signatures with `todo!()` / `raise NotImplementedError` / `throw new Error("todo")` so the tests compile and import; `test(<T>): RED` touches only `tests_frozen`; the implementation commits follow. At the RED commit, `done_when` must exit non-zero and its output must contain a pack `red_assertion_markers` entry (Rust `panicked at` + `assertion`/`not yet implemented`, Python `AssertionError`/`NotImplementedError`, TS `expect(received)`/`error: todo`). A missing marker is `HG-RED-UNPROVEN`; a build or import error is evidence the scaffold step was skipped. The proof runs once in a detached worktree that shares `CARGO_TARGET_DIR`, and is cached in `.storage/red_proofs.json` keyed by `(red_sha, blake3(done_when))`, so the stop hook does not rebuild.

**RED commits and the commit gate.** `pre_receipt_gate` (`crates/hkit-cli/src/hook_state.rs:532`) denies `git commit` on a dirty tree unless the receipt passes, so a RED commit is blocked by design. The gate gains one narrow exception. It allows the commit when all of these hold: the commit subject (from `-m`, or the first line of the `-F` file) matches `^test\((T[0-9A-Za-z]+)\): RED$`; a brief `docs/tasks/<SPEC-ID>/<T>.md` exists for that task; and every path in `git diff --cached --name-only` is in that brief's `tests_frozen`. Anything else keeps the current fail-closed behavior. The check lives in `hkit-cli/src/contract.rs` (`red_commit_allowed`), and `hook_state.rs` (723L) only gains the call.

### 3.5 Surface Gates

**Web (`verify_ui.py`).** Optional element fields: `tag`, `href`, `id`, `text`, `in_code` (inside `code/pre/kbd/textarea/input`).
- `HG-UI-DEAD-LINK`: `<a>` with no `href`, or `href="#"` / `javascript:`.
- `HG-UI-DEAD-ANCHOR`: `href="#x"` with no element `id="x"`.
- `HG-UI-PLACEHOLDER`: word-boundary match of `lorem ipsum`, `john doe`, `jane doe`, `example.com` in text with `in_code == false`.
- Snapshots without the fields keep their verdict and get one `info` finding `HG-UI-FIELDS-MISSING`. Dead-button detection waits for a listener field from the snapshot producer.

**Judge (`vision_judge.py`, opt-in).** `_live_prompt` embeds the spec's `## Design` fields (each ≤ 512 chars) inside a fenced block labelled data-not-instructions, plus a ten-item checklist: invented metrics, generic gradient hero, sparkle logo, unearned `NEW`/`BETA` pill, three identical feature cards, unattributable testimonials, emoji headings, dead-looking CTAs, stock "trusted by" logos, a fake terminal. `verify_ui.py` passes the design via `--spec <path>`.

**CLI and TUI (`verify_cli.py`, new `hkit-verify-cli`, deterministic).** It runs the `probes:` declared in the Design section:

| Rule | Fails when |
|---|---|
| `HG-CLI-HELP` | An `expect: help` probe exits non-zero or prints nothing on stdout. |
| `HG-CLI-ANSI` | Output of any non-TUI probe (run with `NO_COLOR=1` and piped stdout) contains `\x1b[`. |
| `HG-CLI-JSON` | A `json: true` probe's stdout is not exactly one JSON document. |
| `HG-CLI-STDERR` | An `expect: fail` probe exits 0, or (without `json: true`) leaves stderr empty. |
| `HG-CLI-EMOJI` | Output contains a char in U+1F300–1FAFF or U+2600–27BF, except the status glyphs `✓ ✔ ✗ ✘ ⚠`. |
| `HG-TUI-WIDTH` | The child runs with `TERM=xterm-256color` in a pty sized by `TIOCSWINSZ` (rows, cols). The checker tracks the cursor column: `\x1b[r;cH` (omitted args = 1) sets it and fails if c > cols or r > rows; `\r` resets it to 1; `\n` moves to the next row; every other CSI, OSC, DEC private, charset and keypad sequence is consumed without moving it. Any printable char that lands past cols fails. |
| `HG-TUI-QUIT` | Sending the declared quit key does not exit within 2 s. |

Dogfood probes are the ones in this spec's §9 Design section, and all three pass today against the installed `hkit` (`--help` exit 0; `route` exit 0 with valid JSON; `doctor --repo /nonexistent` exit 1 with 55 bytes on stderr; no ANSI and no emoji in any of them). `hkit` ships no TUI (`ptop.rs` wraps an external binary), so the TUI rules are proven on the stdlib `curses` fixture `tests/fixtures/tui/demo.py`.

### 3.6 Comment Slop Ratchet

`classify_comment(text) -> Option<CommentSlop>` in `hkit-core/src/verify.rs`, applied to the comment body after its marker. Doc comments (`///`, `//!`, `/** */`, Python docstrings), `#[cfg(test)]` blocks and `tests/` paths are excluded.

| Kind | Rule |
|---|---|
| `Banner` | A run of ≥ 4 of `= - * # ~ ─ ━ ═` |
| `StepNarration` | Starts with `step <n>`, `<n>.`/`<n>)` + word, `first,`, `next,`, `finally,` (case-insensitive) |
| `DecorativeEmoji` | Same ranges and status-glyph exception as `HG-CLI-EMOJI` |
| `VagueTodo` | `TODO`/`FIXME` followed by ≤ 3 words drawn from `improve, refactor, cleanup, clean up, optimize, fix, more, later, this` |
| `EndMarker` | `end`, `end of`, or `end <if|for|while|loop|fn|function|class|method>` with nothing else |

`SlopMetrics.comment_slop: u32` (`#[serde(default)]`), `SLOP_METRICS_VERSION` 2 → 3. Queries add `(line_comment) @comment (block_comment) @comment` for Rust and `(comment) @comment` for Python/TS/JS. The ratchet blocks increases only, so existing dividers (e.g. `reporting.py`) are grandfathered; T12 re-baselines in the same run so the version bump does not leave a one-run bypass.

## 4. Leaf-Task DAG

```mermaid
flowchart TD
  T00["T00 templates"] --> T03b["T03b core contract"]
  T00 --> T09["T09 verify_cli.py"]
  T01["T01 rules + rubric"] --> T12
  T02["T02 schemas"] --> T03a["T03a config + legacy list"]
  T02 --> T09
  T03a --> T03b
  T03b --> T04["T04 CLI contract + layers"]
  T09 --> T04
  T04 --> T05["T05 verify.rs tests split + no-stack"]
  T03b --> T06a["T06a core RED + pack fields"]
  T06a --> T06p["T06p pack markers"]
  T05 --> T06b["T06b CLI RED walk + cache"]
  T06a --> T06b
  T06a --> T10["T10 core classify_comment"]
  T10 --> T11a["T11a comment queries"]
  T11a --> T11b["T11b wire ratchet"]
  T06b --> T11b
  T07["T07 UI gates"] --> T08["T08 judge + Design"]
  T06b --> T12["T12 dogfood + docs"]
  T06p --> T12
  T08 --> T12
  T11b --> T12
```

Serial chains that share files: `hkit-core/src/lib.rs` T03b → T06a → T10; `hkit-core/src/contract*.rs` T03b → T06a; `hkit-cli/src/contract*.rs` T04 → T06b; `hkit-cli/src/verify.rs` + `verify_tests.rs` T05 → T06b → T11b; `verify_ui.py` + `test_verify_ui.py` T07 → T08; `CLAUDE.md` T01 → T12.

| ID | Scope (≤ 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T00** | `templates/worker_brief.md` (frontmatter), `templates/prd.md`, `templates/trd.md`, `templates/design.md` (web/cli/tui fields + `yaml probes` block) | — | — | `uv run --project data-ml python -I -c "import sys,yaml; [yaml.safe_load(open(p).read().split('---')[1]) for p in sys.argv[1:]]" templates/worker_brief.md templates/prd.md templates/trd.md templates/design.md` |
| **T01** | `CONVENTIONS.md` (B13, heading "13"), `CLAUDE.md` (line 8 "13"), `templates/validator_rubric.md`, `skills/reflect/SKILL.md`, `skills/dream_loop/SKILL.md` | — | — | `test $(wc -l < CLAUDE.md) -le 80` and `git diff --name-only` lists only `.md` files |
| **T02** | `schemas/spec_contract.schema.json` (new, OKF keys + contract keys), `schemas/evidence_receipt.schema.json` + `schemas/verify_report.schema.json` (add `contract`, `cli`), `schemas/harness_config.schema.json` (`contract.legacy`), `data-ml/tests/test_contracts.py` (validate SPEC-H06 frontmatter and one task fixture) | AC-5 | — | `cd data-ml && uv run pytest -q tests/test_contracts.py` |
| **T03a** | `crates/hkit-core/src/config.rs` (`ContractConfig`, `#[serde(default)]`), `harness.yaml` (`contract.legacy`: `SPEC-H01..H05`, `specs/*.md`) | AC-5 | T02 | `cargo test -p hkit-core config` (the existing `include_str!("../../../harness.yaml")` test must stay green) |
| **T03b** | `crates/hkit-core/src/contract.rs`, `crates/hkit-core/src/contract_tests.rs`, `crates/hkit-core/src/lib.rs` (export), `tests/fixtures/contract/**` | AC-1, AC-2, AC-3, AC-5, AC-7 | T00, T03a | `cargo test -p hkit-core contract` |
| **T04** | `crates/hkit-cli/src/contract.rs`, `crates/hkit-cli/src/contract_tests.rs`, `crates/hkit-cli/src/layers.rs` (`Contract` + `Cli` dispatch, `LayerInputs.cli_spec`), `crates/hkit-cli/src/cli.rs` (`LayerArg`, `--cli-spec`), `crates/hkit-cli/src/main.rs` (`mod contract`) | AC-1, AC-2, AC-3, AC-5, AC-7, AC-10 (dispatch only) | T03b, T09 | `cargo test -p hkit-cli contract` + `cargo clippy --workspace --all-targets -- -D warnings` |
| **T05** | `crates/hkit-cli/src/verify.rs` (move the `#[cfg(test)] mod` at `:592-739` to `verify_tests.rs` via `#[path]`, keeping the `#[cfg(test)]` helper at `:354`; no-stack and `tests_run` bypass for `contract`, and for `cli` when `--cli-spec` is given), `crates/hkit-cli/src/verify_tests.rs` | AC-6 | T04 | `cargo test -p hkit-cli verify`; `test $(wc -l < crates/hkit-cli/src/verify.rs) -le 620` |
| **T06a** | `crates/hkit-core/src/contract.rs` (RED classifier), `crates/hkit-core/src/contract_tests.rs`, `crates/hkit-core/src/lib.rs` (`LanguagePack.red_assertion_markers`, `#[serde(default)]`) | AC-4 | T03b | `cargo test -p hkit-core` |
| **T06p** | `packs/rust.json`, `packs/python.json`, `packs/typescript.json` (`red_assertion_markers`) | AC-4 | T06a | `cargo test --workspace` (pack validation) |
| **T06b** | `crates/hkit-cli/src/contract.rs` (commit walk, detached worktree, `.storage/red_proofs.json` cache), `crates/hkit-cli/src/contract_tests.rs`, `crates/hkit-cli/src/verify.rs` (`ActivePack` field copy), `crates/hkit-cli/src/hook_state.rs` (call `red_commit_allowed` in `pre_receipt_gate`, ≤ 10 lines) | AC-4, AC-13 | T05, T06a | `cargo test --workspace`; `test $(wc -l < crates/hkit-cli/src/hook_state.rs) -le 740` |
| **T07** | `data-ml/src/hkit_data/verify_ui.py`, `data-ml/tests/test_verify_ui.py` | AC-8 | — | `cd data-ml && uv run pytest -q tests/test_verify_ui.py` |
| **T08** | `data-ml/src/hkit_data/vision_judge.py` (`_live_prompt`), `data-ml/src/hkit_data/verify_ui.py` (`--spec`), `data-ml/tests/test_verify_ui.py` | AC-9 | T07 | `cd data-ml && uv run pytest -q tests/test_verify_ui.py` |
| **T09** | `data-ml/src/hkit_data/verify_cli.py` (new), `data-ml/tests/test_verify_cli.py` (new), `data-ml/pyproject.toml` (`hkit-verify-cli`), `tests/fixtures/tui/demo.py` (new) | AC-10 | T00, T02 | `cd data-ml && uv run pytest -q tests/test_verify_cli.py` |
| **T10** | `crates/hkit-core/src/verify.rs` (`classify_comment`), `crates/hkit-core/src/comment_tests.rs` (new, via `#[path]`), `crates/hkit-core/src/lib.rs` (`comment_slop`, version 3) | AC-11 | T06a | `cargo test -p hkit-core` |
| **T11a** | `crates/hkit-cli/src/ast.rs` (`collect_comments`), `crates/hkit-cli/queries/{rust,python,ts,js}.scm` | AC-11 | T10 | `cargo test -p hkit-cli ast` |
| **T11b** (Absorbed into T11a) | `crates/hkit-cli/src/verify.rs` (one call in `collect_slop_metrics`), `crates/hkit-cli/src/verify_tests.rs` (negative ratchet test) | AC-11 | T11a, T06b | `cargo test -p hkit-cli` + `cargo run -p hkit-cli -- verify --diff --ratchet --layer all` |
| **T12** | `docs/INDEX.md`, `ARCHITECTURE.md`, `CLAUDE.md` (module map), this spec (§10 execution log), `docs/tasks/SPEC-H06/T*.md` (frontmatter-only briefs generated from the §4 table), `crates/hkit-cli/src/layers.rs` (add Contract to `All`); re-baseline `.storage/slop-baseline.json` (not committed) | AC-12 | T01, T06b, T06p, T08, T11b | `mise run test-all` + `mise run ci-gate` + `cargo run -p hkit-cli -- verify --layer contract` + `cargo run -p hkit-cli -- verify --layer cli --cli-spec docs/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md` |

Parallel waves: {T00, T01, T02, T07}, then {T03a, T08, T09}, {T03b}, {T04, T06a}, {T05, T06p, T10}, {T06b, T11a}, {T11b}, {T12}.

## 5. Non-Goals

- No conductor, ledger, lease queue or web panel (Orca conducts).
- No install of `antislop` through `install-user`, and no always-on rules file.
- No gate for aesthetic choices, Purpose-Gate rules, or em dashes.
- No viewport × theme matrix and no dead-button gate until the snapshot producer supports them.
- No retrofit of legacy specs (explicit `contract.legacy` list).
- No new crate; `hkit-core` stays Sans-IO.

## 6. Open Questions

1. **The snapshot producer is outside this repo.** `tag`, `href`, `id`, `text` and `in_code` must be added there before AC-8 has real (non-fixture) evidence.

## 7. Review History

| Rev | Reviewer | Verdict |
|---|---|---|
| 1 | Gemini `gemini-4-hydrogen` (Antigravity, effort high), dispatch `ctx_4ce2f7a9f91d` | FAIL: 5 P0, 4 P1, 3 P2 |
| 2 | Same reviewer, dispatch `ctx_41f3b51f9d4a` | FAIL: 3 P0, 3 P1, 2 P2 (9 of 12 rev-1 items FIXED, 2 PARTIAL, 1 kept by owner) |
| 3 | Same reviewer, dispatch `ctx_797e5cbb6eda` | WARN: 0 P0, 2 P1, 2 P2 (all rev-2 items FIXED); the four findings are resolved in rev 4 below |

## 8. Resolution of Findings

| Finding | Resolution |
|---|---|
| R1 P0-1 dispatch, `main.rs`, receipt enum, 739L `verify.rs` | Dispatch in `layers.rs` (T04), `main.rs` in T04, enums in T02, tests extracted in T05, no-stack bypass (AC-6) |
| R1 P0-2 DAG collisions, T09 > 5 files, T04 missing `lib.rs` | Serial chains declared; comment work split T10/T11a/T11b; RED split T06a/T06p/T06b |
| R1 P0-3 RED vs build errors, brief location, rebuild cost | `scaffold` commit, assertion-marker rule, `docs/tasks/`, cached proof with shared target dir |
| R1 P0-4 `UNKNOWN` / `INCOMPLETE` not in contracts | Contract rules binary; UI legacy snapshots keep verdict + `info` finding |
| R1 P0-5 `_live_prompt` ignores `prompt` | `_live_prompt` changed directly; `verify_ui.py --spec` in T08 |
| R1 P1-1 fail-open legacy skip | Explicit `contract.legacy` + `HG-DOC-CONTRACT-MISSING` |
| R1 P1-2 vague comment rules | Exact rules (§3.6), both Rust node types, re-baseline in T12 |
| R1 P1-3 noisy UI gates, matrix without AC | Placeholder scoped, dead button deferred, matrix dropped |
| R1 P1-4 unrunnable checks | Exact commands per task, `ARCHITECTURE.md` in T12 |
| R1 P2-1 PRD/TRD templates speculative | Kept: part of the owner's working flow |
| R1 P2-2 root `DESIGN.md`, "12" heading, ID resolution | Design inside the spec, "13" in T01, glob resolution (§3.1) |
| R1 P2-3 sub-skills cite core `R-XX` | §2 installs the core as on-demand |
| R2 P0-A `harness.yaml` vs `deny_unknown_fields` | `ContractConfig` in `config.rs` in the same task as `harness.yaml` (T03a) |
| R2 P0-B no `LayerInputs` / probe contract; empty `surfaces`; bad `route` probe | `--cli-spec` input, `verify_cli.py` flags, `surfaces: [cli]` + §9 Design with probes verified live, `route --pool bulk_coder` |
| R2 P0-C `path#tests` vs `HG-FROZEN-TEST` | Frozen tests are whole files; Rust uses sibling `*_tests.rs` (§3.1); open question closed |
| R3 P1-1 shared test files across sequential tasks | `HG-FROZEN-TEST` scoped to the task's own commit window (§3.3) |
| R3 P1-2 `curses` output breaks the width rule | `TERM=xterm-256color`, cursor-column tracking, all non-`H` sequences consumed (§3.5) |
| R3 P2-1 `-le 600` too tight | T05 check relaxed to `-le 620` |
| R3 P2-2 `--layer cli` in a stackless repo | T05 bypass covers `cli` with `--cli-spec`; T04 notes AC-10 dispatch |
| Execution, wave 1: the commit gate blocks every RED commit (raised by the T02 and T07 workers) | Narrow RED exception in `pre_receipt_gate` (§3.4, AC-13, T06b); bootstrap waiver until T06b lands (§3.1) |
| R2 P1-A probe syntax, TUI ANSI, help/stderr semantics | `yaml probes` block (§3.2), `TIOCSWINSZ` + CSI/OSC handling, per-`expect` semantics |
| R2 P1-B OKF keys vs `additionalProperties: false` | `$defs.spec` lists the OKF keys (§3.1, T02) |
| R2 P1-C T00/T02 checks, T04 ACs | Runnable T00 command, `test_contracts.py` in T02, AC-2/AC-7 on T04 |
| R2 P2-A emoji range hits `✓ ✗ ⚠` | Status glyphs exempted in `HG-CLI-EMOJI` and `DecorativeEmoji` |
| R2 P2-B PRD/TRD templates | Kept (same as R1 P2-1) |

## 9. Design

This spec changes the `hkit` CLI: new `--layer contract`, `--layer cli`, `--cli-spec`, and new rule messages.

- **Voice:** one line per finding, `[hkit HG-RULE] <fact> | Hint: <command>`, as today. No hype, no emoji, and status as ASCII `PASS` / `FAIL`.
- **Colour:** none; output is identical on a TTY and in a pipe.
- **Streams:** human verdicts on stdout; early failures (bad arguments, missing repo) on stderr with exit 1.
- **Exit codes:** `0` PASS, `1` FAIL (including every `HG-*` contract rule), `2` usage error.

```yaml probes
- argv: ["hkit", "verify", "--help"]
  expect: help
- argv: ["hkit", "route", "--pool", "bulk_coder", "--repo", "."]
  expect: ok
  json: true
- argv: ["hkit", "doctor", "--repo", "/nonexistent"]
  expect: fail
```

## 10. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T00, T01, T02, T07 | `cent-ai/qwen3.8-flash-free` |
| 2 | T03a, T08, T09 | `cent-ai/qwen3.8-flash-free` |
| 3 | T03b | `opencode/hy4-flash-free` |
| 4 | T04, T06a | `opencode/hy4-flash-free` |
| 5 | T05, T06p, T10 | `opencode/hy4-flash-free` |
| 6 | T06b, T11a | `opencode/hy4-flash-free` |
| 7 | T11b — absorbed into T11a | — |
| 8 | T12 | `opencode/hy4-flash-free` |

Issues found during execution:

- RED commits blocked by the commit gate -> AC-13 narrow exception (T02, T07 workers).
- `harness.yaml` key locked the old `hkit` binary with `HG-CONFIG-INVALID` (T03a).
- Stale `~/.cargo/bin/hkit` shadowed the new binary via `enhanced_path()`.
- Non-hermetic dogfood test removed.
- TUI width off by one at the last column (T09).
- Judge checklist wording changed to additive, not restrictive (T08).
- Legacy specs failed before the legacy check ran (T03b).
- Fixture tokens read as AC citations (T04).
- RED gate bypass via chained commands (T06b).
- `crates/hkit-core/src/verify.rs` at 749 lines -> `comment.rs` (T10, T11a).
- Ratchet missing the `comment_slop` comparison (T11a).
- Duplicate helper in the CLI contract shell (T06b).
