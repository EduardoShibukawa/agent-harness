---
type: Spec
id: SPEC-H79
title: "Docs by App, Flexible Epic/Spec, Required Task"
horizon: V2
acs:
  AC-1: "Each app (agent, orchestrator, workshop, hkit, data-ml) has docs/apps/<app>/specs/ and docs/apps/<app>/tasks/ folders."
  AC-2: "The worker template and worker_done require a task."
  AC-3: "The roadmap links to the app folders."
delivery: partial
delivery_note: "no task; risk/docs globs miss docs/apps/*/specs"
---

# SPEC-H79 — Docs by app, flexible epic/spec, required task

## Vision
Keep one global vision/roadmap, and move specs/tasks under each app.

## Hierarchy
- Vision: required, global.
- Epic: optional, default "misc".
- Spec: optional but recommended.
- Task: required for all agent work.

## Scope
- Create `docs/apps/<app>/specs/` and `docs/apps/<app>/tasks/`.
- Move existing specs/tasks by app.
- Update templates to require task and app field.
- Update worker_done to require task id.

## Apps
- agent
- orchestrator
- workshop
- hkit
- data-ml

## Non-goals
- No code logic changes.
- No migration of old history beyond move.

## Done when
- Each app has specs/tasks folders.
- Template and worker_done enforce task.
- Roadmap links to app folders.