---
type: Spec
id: SPEC-H71
title: "Agent Goal Loop — keep working until verification passes"
description: "Add a goal command for the built-in agent that repeats turns until an explicit verifier passes, persists goal state, and feeds verifier failures back to the agent."
rag_index: false
tags: [spec, agent, goal, verifier, workshop, v1]
related:
  - docs/specs/SPEC-H68-agent-runtime-and-adlc-compat.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H70-verify-hints-and-compiler-error-guidance.md
created: 2026-12-19T00:00:00Z
updated: 2026-12-19T00:00:00Z
horizon: V1
status: active
delivery: partial
delivery_note: "buggy: crashes without --verify, substring DONE, drops last verifier output"
acs:
  AC-1: "`mix workshop.goal --goal ... --verify <cmd>` repeats turns while the verifier fails and stops only when the verifier exits 0 (or on DONE when no verifier is given)."
  AC-2: "Goal state is persisted in `<workdir>/.storage/goal.json` with goal, turn, max_turns, status, verify_exit, and verify_tail."
  AC-3: "On verifier failure, the last 2000 characters of verifier output are fed back to the agent as the next user message."
  AC-4: "Hitting max turns writes status incomplete and exits nonzero; the run never reports completion on failed verification."
  AC-5: "Future: the goal verifier can call harness verify and spec AC checks without changing the goal loop."
---

# SPEC-H71 — Agent Goal Loop (V1)

> **Status:** Draft. The first slice is implemented in `workshop.goal`; tests and harness verifier integration are pending.

## 1. Problem

The built-in agent stops when the model says it is done. That can leave work incomplete. Current agents use a goal loop that keeps working until a verifier proves completion.

## 2. Goals (V1)

1. Add a goal loop to the built-in agent (`mix workshop.goal`).
2. Accept a verifier command with `--verify`.
3. Continue turns until the verifier passes.
4. Persist goal state and the last verifier output.
5. Feed verifier errors back to the agent.
6. Exit nonzero when max turns are reached.

## 3. Non-Goals (V1)

1. No daemon or background scheduler.
2. No automatic merge.
3. No new verifier engine; reuse shell commands and `hkit verify` later.

## 4. Design

- `Mix.Tasks.Workshop.Goal` runs `Workshop.Agent.turn/2` in a loop.
- Completion check: run `bash -lc <verify>` in the workdir. Exit 0 means complete.
- Without `--verify`, keep the DONE marker fallback.
- State file: `<workdir>/.storage/goal.json`.
- Each failed turn appends a user message with the verifier tail.
- The goal loop is bounded by `--max-turns` (default 5).

## 5. Verification

1. `mix workshop.goal --goal ... --verify "test -f done.txt"` completes and writes `status: complete`.
2. A failing verifier never reports completion; max turns writes `status: incomplete` and exits 1.
3. `mix format --check-formatted`, `mix test`, and `hkit verify --diff --ratchet --layer all` pass.
4. Future task: run `hkit verify` or spec AC checks as the verifier.
