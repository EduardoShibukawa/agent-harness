---
name: hkit-orchestrate
description: Use when splitting a task into disjoint worker slices and dispatching them to a pool.
---

# Orchestrate — Design Gate, Disjoint Slices, Dispatch

## 1. Draft the 10-line Design Gate (before any edits)
Reproduce the `templates/worker_brief.md` Design Gate in ≤10 lines:
1. Edit / Delete: what changes and what gets deleted.
2. Simplest Deep Module: how to avoid single-caller wrappers/traits/files.
3. Open Ambiguities: none, or the exact blocking question.

## 2. Declare ownership and non-goals
- List each worker's exact owned paths (must be disjoint across slices).
- List forbidden crates, docs, harness.yaml, and read-only repos explicitly.

## 3. Pick a pool per slice
```
hkit route --pool bulk_coder --repo .
hkit route --pool arch_reviewer --repo .
hkit route --pool frontier_reasoner --repo .
```
Match `roles.json`: implementer→bulk_coder, reviewer→arch_reviewer, orchestrator→frontier_reasoner.

## 4. Assess blast radius before dispatch
```
hkit intel --impact --repo .
```

## 5. Dispatch with a worker brief
- One brief per slice from `templates/worker_brief.md`.
- Each worker emits a `worker_result` JSON validated against `schemas/worker_result.schema.json`.
- For OpenCode, create the worktree first (`orca worktree create --base-branch main ...`) then dispatch with `worker-start --worktree name:<n> --agent opencode --model <id>` (OpenCode has no `new-child`); always pass `--base-branch main` explicitly.
- Remove a child worktree with `orca worktree rm --worktree path:<p>` (or `git worktree remove <p>`): the PreToolUse hook then copies its `.storage/harness/hook_events.jsonl` to `.storage/harness/worker_events/<name>.jsonl` first; `name:`/`id:` selectors lose those events.
- For 8k-output models, slice the task into <= 3 files and remind the worker that its last action is `orca orchestration send --type worker_done --task-id <task_id> --outcome succeeded|failed` (`--task-id` is required).

## 6. Gate the merge
```
hkit verify --diff --ratchet --layer all
```
Only merge slices whose `status == DONE` and whose evidence refs pass. Then hand off to `hkit-release`.

## 7. Dispatch and verification rules (learned 2026-12-23)

- Child worktrees must pass `--base-branch <coordinator branch>` (F8).
- Every brief has a DISCRIMINATING real check: the old build allows, the new build denies, or vice versa (F8).
- The goal/worker verifier encodes every AC (one grep/assert per AC) plus at least one real boundary call per external system (provider, Keychain, CLI) (F1).
- Workers run the same full gate the merge runs (`hkit verify --diff --ratchet --layer all`), never a subset (F5).
- The dogfood goal loop runs from a stable runtime (merged tree), with `--workdir` pointing at the change (F3).
- Judges get the diff via stdin and run without hkit hooks; JEV first, codex for critical paths (F6, F9).
- Provider fallback order and quota awareness before dispatch (F4).
