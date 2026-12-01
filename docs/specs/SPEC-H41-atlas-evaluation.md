---
type: Spec
id: SPEC-H41
title: Evaluate atlas — Mine Ideas, Measure Alone and With hkit, Decide per Idea
description: "atlas (github.com/bloodfeast/atlas, Apache-2.0, Rust, v0.13.0) is a local MCP server + Claude Code hooks that claims large token savings (tool output behind handles + digests, exact-range code reads, relevance-gated memory recall). Three tracks: (A) map its mechanisms onto hkit feature groups from source, no install; (B) measure none / hkit / atlas / hkit+atlas on the SPEC-H39 task suite with an isolated, pinned install; (C) decide per idea: adopt atlas as a companion, port the idea into hkit, or reject — with evidence."
rag_index: false
tags: [spec, atlas, evaluation, context-economy, token-reduction, a-b, external-tool]
related:
  - docs/INDEX.md
  - docs/specs/SPEC-H37-feature-catalog-and-usage-signal.md
  - docs/specs/SPEC-H38-feature-toggles-shadow-mode.md
  - docs/specs/SPEC-H39-feature-baseline-and-ablation.md
  - docs/specs/SPEC-H29-token-reduction.md
  - docs/specs/SPEC-H31-symbol-map.md
  - docs/specs/SPEC-H34-post-compact-capsule.md
created: 2026-12-01T00:00:00Z
updated: 2026-12-01T00:00:00Z
horizon: V2
adrs: [ADR-H04]
status: draft
acs: [AC-1, AC-2, AC-3, AC-4, AC-5]
---

# SPEC-H41 — Evaluate atlas

> **Program:** extension of the feature-value study (H37–H39). **Owner request (2026-12-01):** test atlas, use it with hkit, or take what works and improve hkit. **Depends on:** Track A none; Track B on the SPEC-H39 runner (`harness/feature_ab/runner.py`) and task suite. **Baseline:** `EduardoShibukawa/spec-h37-h39-features` @ `8fbd269`.

## 1. Context

What atlas claims (README and wiki, v0.13.0):
- Large tool output stays on disk behind a short handle, and the model gets a digest (PostToolUse `updatedToolOutput` for Bash/Read/Grep).
- Code reads get exact item ranges.
- Project memory (rules, decisions, journals, handoffs) is recalled by relevance on each prompt, at about 50 tokens per prompt.
- Its tool list was cut from 47 tools (5,930 tokens) to 14 tools (about 1,510 tokens).
- It measured shell reads at 36% of a builder session and startup context at another 35%.

It also has compaction cards, agent caps, orchestration lanes and Jira/Confluence integration.

**Why it matters here:** its core overlaps hkit's `context_economy` group (hints, symbol map SPEC-H31, post-compact capsule SPEC-H34, context budget), which SPEC-H37 left as "measure in H39". The savings figures are self-reported; the SPEC-H39 runner can measure them independently.

**Risks found before any install:**
- **Hosts:** hooks are Claude-Code-first. On OpenCode only the MCP tools are confirmed; its OpenCode plugin is "untested", and without hooks the savings estimate falls to "about 40%" (never measured).
- **Interaction with hkit:** it rewrites tool output (`updatedToolOutput`), which can interact with hkit's loop guards (read counts) and receipts.
- **Fail-open vs fail-closed:** its hooks fail open ("prints nothing and the event passes"); hkit fails closed.
- **Automatic network activity:** signed auto-update is on by default, and it fetches a ~35 MB embedding model on first start.

## 2. Acceptance Criteria

### Track A — Mine ideas (no install, read-only)
- **AC-1 (Mechanism map).** `docs/reports/2026-12-xx-atlas-idea-map.md` lists each atlas mechanism relevant to hkit with: what it does, where in its source (`file:line` at tag `v0.13.0`), which hkit group it maps to (`context_economy`, `anti_loop`, `completion_proof`, `sdlc_discipline`, `code_quality`, or "new"), the closest existing hkit feature, its claimed effect and how atlas measured it, and a first guess at the outcome: **companion** (use atlas as is), **port** (re-implement the idea in hkit), or **skip**. Required mechanisms at minimum:
  - handles and digests for large tool output;
  - exact-range reads;
  - relevance-gated recall with token budget and floors;
  - tool-list budget test;
  - compaction cards and PreCompact instructions;
  - `--token-report` method;
  - agent caps.
  Out of scope: Jira/Confluence, PR events, Obsidian vault UI.
- **AC-2 (Fit check).** For each port/companion candidate, the report states:
  - whether it respects hkit's invariants: Sans-IO core, `<= 750L` per file, 2 crates, fail-closed, Bronze read-only, no network at hook time;
  - the smallest hkit change it implies;
  - its likely interaction with existing gates.
  Apache-2.0 attribution rules for any ported code are noted (NOTICE).

### Track B — Measure (isolated, pinned)
- **AC-3 (Isolated install + host).**
  - **Pinning:** atlas is built from source at tag `v0.13.0` (record the commit SHA), with auto-update off and the embedding model pre-fetched and checksum-verified once before the batch. The run records whether recall was lexical or semantic.
  - **Isolation:** every run uses its own temp `HOME` (or `CLAUDE_CONFIG_DIR`) holding only the arm's config, and the owner's real Claude Code config and `~/.local/bin/hkit` are never touched. The runner asserts that the owner's `~/.claude/settings.json` hash is unchanged after the batch.
  - **Host:** Claude Code headless (`claude -p`), because atlas hooks are Claude-first. This needs a Claude host in the SPEC-H39 runner, added as a separate module (`harness/feature_ab/claude_host.py`, `<= 300L`).
  - **Model:** one fixed model, `claude-haiku-5-5`. It is paid, so the batch needs owner approval with a cost estimate first.
- **AC-4 (Four arms).**
  - **Arms:** `none`; `hkit` (deny profile); `atlas`; `hkit+atlas`. Run on the 4 SPEC-H39 tasks, n=5 each, 80 runs.
  - **Metrics:** the same as SPEC-H39 AC-3 (hidden-test pass rate with Wilson intervals, defect escapes, active tokens, wall time, tool calls), plus atlas's own `--token-report` per atlas run.
  - **Interaction checks:**
    - In `hkit+atlas`, record the hook order.
    - Record whether hkit loop guards miscount reads that atlas replaced with handles.
    - Record whether hkit receipts and stop gates still pass on correct work, and whether any hkit deny was bypassed.
  - **Report:** `docs/reports/2026-12-xx-atlas-ab.md`. This table is separate from the SPEC-H39 OpenCode baseline and is never merged into it.

### Track C — Decide
- **AC-5 (Decision per idea).** For each AC-1 mechanism, give one outcome with the evidence row that justifies it:
  - **companion:** recommend atlas alongside hkit, and say how to configure both;
  - **port:** open a follow-up spec to implement the idea in hkit;
  - **skip.**
  Any companion recommendation must show that `hkit+atlas` does not weaken a `safety` or `completion_proof` gate. No atlas code enters this repo under this spec.

## 3. Non-Goals

- No install of atlas into the owner's real Claude Code, OpenCode or shell environment.
- No porting of code in this spec. Ports are follow-up specs.
- No change to hkit gates.
- No Jira/Confluence/PR-event/vault-UI evaluation.
- No mixing with the SPEC-H39 baseline table.
- No use of paid runs before owner approval.
- Track B does not start before the SPEC-H39 baseline finishes, so the two batches do not compete for attention or quota.

## 4. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-2 | `docs/reports/2026-12-xx-atlas-idea-map.md` (read atlas at `v0.13.0` via `gh api` / a temp clone under `.storage/atlas-src/`, never installed) | — |
| T02 | AC-3 | `harness/feature_ab/claude_host.py`, `harness/tests/test_feature_ab_claude.py`, `harness/feature_ab/atlas_env.sh` or `.py` (build + isolated config) | SPEC-H39 T03 merged |
| T03 | AC-4 | `.storage/feature_ab/atlas/*`, `docs/reports/2026-12-xx-atlas-ab.md` | T02 + SPEC-H39 T04 done + owner approval of the Haiku batch |
| T04 | AC-5 | `docs/reports/2026-12-xx-atlas-ab.md` (decision section), follow-up spec stubs if any | T01, T03 |

Antigravity judges the T01 report and the T03/T04 reports.

## 5. Verification (fail-closed)

`uv run ruff format --check harness/ && uv run ruff check harness/ && uv run pytest -q harness/tests/`; the owner-config hash check from AC-3; `hkit verify --diff --repo .` PASS; every number in the reports reproducible from `.storage/feature_ab/atlas/results.jsonl` with the command the report states.

## 6. Log

- 2026-12-01: drafted by the top coordinator at the owner's request, from the atlas README, wiki ("Other MCP clients", "Memory store and hooks") and the `v0.13.0` source tree.
