---
app: <agent|orchestrator|workshop|hkit|data-ml>
epic: misc
spec: SPEC-<id>
task: T<nn>
acs: [AC-<n>]
touch: ["<exact/path/allowed/to/change>"]
tests_frozen: []
done_when: "<exact verification command>"
---

# Worker Brief Template (`hkit`)

> Hierarchy (SPEC-H79): **Vision** (required, global) → **Epic** (optional, default `misc`) → **Spec** (optional but recommended) → **Task** (required for all agent work). `app` and `task` are required fields.

## 0. Trace Seed (dogfood gap #2 — faça isto primeiro)
```bash
export TRACEPARENT="00-<trace-id-32hex>-<span-id-16hex>-01"
export TRACESTATE="orca.worktree=<worktree>,orca.run_id=<run_id>,parent=<task>"
~/.local/bin/hkit run worker-env --spec "<spec>" --agent opencode --worktree <worktree> --model <model>
```
Cole os blocos `export` impressos pelo comando acima no spec do worker.

## 1. Verifiable Objective (What, Not How)
- **App (required):** `<agent|orchestrator|workshop|hkit|data-ml>`
- **Task ID (required):** `<T-id>`
- **Epic (optional, default `misc`):** `<epic>`
- **Spec (optional, recommended):** `<SPEC-id>`
- **Deliverable & Acceptance Criteria:** `<exact schema/behavior/command checks>`

## 2. Ownership & Immutable Non-Goals
- **Owns (disjoint):** `<exact paths allowed to change>`. The `touch` key in the frontmatter is the machine-checked source of truth; this line is for human readers only.
- **RED commit:** the subject is exactly `test(<SPEC-ID> T<nn>): RED`, and it stages only `tests_frozen` paths (SPEC-H28).
- **Non-Goals (FORBIDDEN):** `<explicit list of deferred features, crates, and read-only repos>`

## 3. Minimalism Budget
- **New files:** `<= <N>`
- **Estimated net diff:** `<= <X> LOC`

## 4. Design Gate (<= 10 lines BEFORE editing code)
1. **Edit / Delete:** `<what changes and what gets deleted>`
2. **Simplest Deep Module:** `<how to avoid single-caller wrappers/traits/files>`
3. **Open Ambiguities:** `<none or exact question>`
4. **Judicious tests (EGD Lite):** ask open ambiguities via `orca orchestration ask` before coding; write <= 60 lines of boundary/negative tests plus 1 bounded `random.Random(42)` property check; map every AC to an executed test receipt before `worker_done`.

## 5. High-Risk Invariants to Prove
- `<negative test / conservation / security canary / mutation sanity check>`

## 6. Mandatory Subtraction Self-Audit (on completion)
- *"What was I able to delete, merge, or simplify before finishing?"*
- Exact verification command output + commit SHA (never `--no-verify`).
- **NO AMEND:** use incremental fixup commits; amended SHAs invalidate the coordinator's merge gate.

## 7. Execution Rules (small-output models)
- Edits <= ~120 lines per call; never rewrite an entire file.
- This brief inlines your ACs and `file:line` anchors. Read only your spec section, by range; never the whole spec at call 0 (SPEC-H29).
- Coordinator: slice each task to fit in ≤ ~70 LLM calls (≤ 2 ACs per task); split it otherwise.
- Read files by line ranges; after compaction, re-read the task spec (`orca orchestration dispatch-show --task <task_id>` or the `--spec-file`) before continuing.
- **Line cap reached: split, never squeeze.** If a touched file would exceed `750` lines, do NOT delete blank lines, comments, constants or checks, and do NOT inline helpers or compact code. The cap signals mixed responsibilities. Find the cohesive group (the functions that share callers and data) and propose moving it to its own module via `orca orchestration ask` (module name, functions moved, why they belong together). Pure logic goes to `hkit-core` (Sans-IO); I/O stays in `hkit-cli`. Reuse an existing helper before writing a new one. Commit the move as a separate pure `refactor(...)` commit (behavior and tests unchanged), then the feature on top. Prefer small single-purpose functions (pure computation separate from I/O), with unit tests on the pure part. This structural split is in scope; it is not a drive-by refactor (CONVENTIONS rule 5).
- For coordinator questions use `orca orchestration ask` and end the turn.
- The LAST action is always `orca orchestration send --type worker_done --task-id <task_id> --outcome succeeded|failed`. (`--task-id` is required.)

## 8. worker_result JSON example (copy this exact shape)
```json
{
  "schema_version": "worker_result/1",
  "task_id": "<T-id>",
  "role": "implementer",
  "pool": "bulk_coder",
  "model_slug": "<provider/model>",
  "status": "DONE",
  "branch": "<branch>",
  "commit_sha": "abc1234",
  "files_changed": [{ "path": "<path>", "lines_after": 0 }],
  "tests_added": 0,
  "commands": [{ "cmd": "<command>", "exit_code": 0 }],
  "summary": "<=1200 chars",
  "blockers": []
}
```
Required fields above; `tests_added` is an integer count, `commands[].cmd` (not `command`). Validate before commit.
