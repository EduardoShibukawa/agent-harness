---
name: hkit-hook-hints
description: Use when a tool result includes hook hints (HG-* or additionalContext); read them before retrying.
---

# Hook Hints — Read Before You Retry

Hook hints are part of the tool result. They are not decoration.

## Rules
- Read every hint in the current result before the next tool call.
- Treat each hint as a constraint: co-change partners, hotspots, cut spans, routes.
- If a hint names a file, open or read it before you edit.
- If a hint warns about a hotspot, prefer targeted edits and run tests.
- Never retry a failed edit without applying the hint first.
- If a hint is unclear, ask or inspect it; do not ignore it.
- Never disable hooks to avoid hints (`HKIT_HINTS=off` is for measurement only).

## Why
Hints carry facts the tool did not print: related files, risky modules, and cut symbols. Ignoring them wastes the turn and repeats work.
