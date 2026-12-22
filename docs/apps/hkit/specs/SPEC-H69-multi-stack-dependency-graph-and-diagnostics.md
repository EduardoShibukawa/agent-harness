---
type: Spec
id: SPEC-H69
title: "Multi-Stack Dependency Graph and Diagnostics (GoGraph-inspired)"
description: "A read-only, cross-language dependency graph builder that emits compiler/linter-style diagnostics for circular dependencies, unused code, and architecture drift across Rust, Python, TypeScript, Elixir and Go."
rag_index: false
tags: [spec, codeintel, graph, diagnostics, v2]
related:
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
created: 2026-12-19T00:00:00Z
updated: 2026-12-19T00:00:00Z
horizon: V2
status: active
delivery: implemented-unverified
acs:
  AC-1: "A command builds a dependency graph for the repo using tree-sitter and language packs, supporting at least Rust, Python, TypeScript, Elixir and Go."
  AC-2: "The graph is queryable by module, file and symbol, with import/export edges and cycle detection."
  AC-3: "Diagnostics are emitted in rustc-style (file:line:col: severity: message) for cycles, unused exports and boundary violations."
  AC-4: "Output is machine-readable (JSON) and human-readable, with stable ordering."
  AC-5: "The graph is read-only: no source file is modified; Bronze paths are never opened for write."
  AC-6: "Large repos are handled with bounded memory and incremental parsing."
---

# SPEC-H69 — Multi-Stack Dependency Graph and Diagnostics (V2)

> **Status:** Draft. Owner idea (2026-12-19): GoGraph-inspired, multi-stack.

## 1. Problem

Agents and humans need a fast, deterministic view of how modules depend on each other
across stacks. Today `hkit codeintel` covers refs/renames but not graph-level
diagnostics like cycles or unused exports.

## 2. Goals (V2)

1. Build a dependency graph from source using tree-sitter and existing language packs.
2. Detect cycles, unused exports and architecture-boundary violations.
3. Emit diagnostics in rustc style for humans and JSON for tools.
4. Stay read-only and Bronze-safe.

## 3. Non-Goals (V2)

1. No auto-fix or code generation.
2. No mutation of Bronze or source files.
3. No new runtime service; CLI only.

## 4. Design

- Reuse `tree-sitter` (CLI-only) and packs under `packs/`.
- New command `hkit graph` (or extend `hkit codeintel`) with `--json` and `--diag`.
- Graph nodes: file, module, symbol; edges: import, call, type-ref.
- Diagnostics sorted by file/line; stable output.

## 5. Verification

1. `hkit graph --repo .` prints a stable graph summary.
2. `hkit graph --diag --json` outputs diagnostics with file:line.
3. No source files changed (git diff empty).
"""