---
type: Spec
id: SPEC-H72
title: "Monorepo Harness Config — `.harness/` root and per-app configs"
description: "Replace the single root harness.yaml with a `.harness/` folder: root defaults in `.harness/config.yaml` and per-app configs in `.harness/<app>/config.yaml`, keeping legacy `harness.yaml` as a fallback."
rag_index: false
tags: [spec, harness, monorepo, config, v2]
related:
  - docs/specs/SPEC-H59-adaptive-project-harness.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
created: 2026-12-19T00:00:00Z
updated: 2026-12-19T00:00:00Z
horizon: V2
status: active
delivery: implemented-unverified
acs:
  AC-1: "`.harness/config.yaml` at the repo root is the root harness config; legacy `harness.yaml` still works when no `.harness/` root exists."
  AC-2: "An app config at `.harness/<relative-app-path>/config.yaml` (or `.harness/<app>/config.yaml`) overrides the root config for commands run in that app."
  AC-3: "Config resolution walks up to the nearest `.harness/` root and stops at the git boundary."
  AC-4: "`hkit verify` and `hkit doctor` load the resolved config; invalid config fails closed."
  AC-5: "Safety-floor fields (protected paths, Bronze/secret rules) are unioned from root and app configs; app config cannot weaken the floor."
  AC-6: "`hkit setup` can write `.harness/config.yaml` and per-app configs in a later slice."
---

# SPEC-H72 — Monorepo Harness Config (`.harness/`)

> **Status:** Draft. Root/app resolution is implemented in the CLI config loader; merge of root + app safety fields and `hkit setup` output are pending.

## 1. Problem

The repo is now a monorepo (`agent-harness`, `data-ml`, `projects/orchestrator`, and others). A single root `harness.yaml` cannot express per-app craft cleanly. It also hides the fixed floor versus project-specific craft.

## 2. Goals (V2)

1. Move the project harness config under `.harness/`.
2. Keep `.harness/config.yaml` as the root config and main source for single-app repos.
3. Allow per-app configs at `.harness/<app>/config.yaml`.
4. Resolve the app config from the app path relative to the repo root.
5. Keep `harness.yaml` as a legacy fallback.
6. Never weaken the safety floor when an app config exists.

## 3. Non-Goals (V2)

1. No daemon or config server.
2. No automatic merge or push.
3. No per-file config fragments in the first slice.

## 4. Design

- Root: `.harness/config.yaml`.
- App override: `.harness/<relative-app-path>/config.yaml`, then `.harness/<first-path-segment>/config.yaml`, then `.harness/<basename>/config.yaml`.
- Resolution walks up to the nearest `.harness/` directory, stopping at `.git`.
- Legacy fallback: `harness.yaml` at the repo root when no `.harness/` exists.
- Safety floor: root `protected_paths` and core invariants stay active for every app.
- Commands use the resolved config: `verify`, `doctor`, hooks, route, context budget.

## 5. Verification

1. `cargo test -p hkit-cli --bin hkit harness_config` covers root/app/legacy resolution.
2. `hkit doctor --repo .` and `hkit verify --diff --ratchet --layer all --repo .` pass with `.harness/config.yaml`.
3. Future: app config merge test and `hkit setup` layout test.
