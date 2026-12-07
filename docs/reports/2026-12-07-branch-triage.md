---
type: Report
title: Unmerged Remote Branch Triage
date: 2026-12-07
status: verified
related:
  - docs/INDEX.md
  - docs/specs/SPEC-H35-egd-judicious-and-deconfounded-probe.md
  - docs/specs/SPEC-H36-project-skill-calibration-and-mcp.md
  - docs/adr/ADR-H06-progressive-project-skills-mcp.md
---

# Unmerged Remote Branch Triage

`main` at `cd3f72f` (PR #56). Four remote branches carry commits not reachable from `main`. Each was compared two-dot against `main` (`git diff --stat main..origin/<branch>`) and inspected for files that `main` lacks.

| Branch | Commits ahead | Unique content on `main`? | Verdict |
|---|---:|---|---|
| `e5-orchestrator` | 25 | No | **Delete** |
| `egd-probe-v2` | 13 | No | **Delete** |
| `egd-probe` | 6 | No | **Delete** |
| `gauntlet-app` | 1 | Yes | **Keep out of `main`** |

## 1. `e5-orchestrator` — superseded by PR #36

Everything the branch introduced already exists on `main`, delivered by `1360ff9 release(E5): consolidate H35/H36 + egd-probe v1/v2 + docs (post-T04) (#36)` and later:

- `data-ml/src/hkit_data/skills_mcp.py` and `data-ml/tests/test_skills_mcp.py` are byte-identical (`git diff` shows no change).
- `hkit-mcp` / `hkit-skills` entry points are in `data-ml/pyproject.toml`.
- `data-ml/src/hkit_data/process_telemetry.py` exists on `main`.
- `test_after` / de-confounded arms are in `harness/egd_probe/prompts.py`.
- `docs/adr/ADR-H06-progressive-project-skills-mcp.md`, `docs/specs/SPEC-H35-…`, `docs/specs/SPEC-H36-…` are on `main`.

The only two-dot difference is that **`main` has one line the branch lacks** (`hkit-feature-usage` in `[project.scripts]`). The branch is strictly older; merging it would delete work.

## 2. `egd-probe-v2` and `egd-probe` — older iterations of the probe

Both predate the consolidation in #36 and the later `e3dec2b feat(egd_probe): --out/--results flags …`. Their only deltas against `main` are **removals**: `egd-probe` lacks `harness/egd_probe/discovery.py` (460 lines), `fixtures/{discovery_spec.md,hidden_test_discovery.py}` and most of the runner; `egd-probe-v2` differs only in four files and has fewer lines than `main` in each. No unique commit survives.

## 3. `gauntlet-app` — unique, unrelated to `hkit`

One commit (`63e9c8e`) vendoring `apps/gauntlet/`: 57 files, ~8.7k lines, its own `pyproject.toml`, CLI, tests and docs. It is a separate product MVP, not a harness change, and adding it to this repository contradicts the subtraction-first invariant and the retirement of the alti product snapshot (SPEC-H21/H22). It also cannot merge cleanly without touching shared schemas (`schemas/harness_config.schema.json`, `packs/typescript.json`).

**Recommendation:** do not merge. Either move it to its own repository (preserving the commit) or delete the branch after the owner confirms nothing in it is still wanted.

## 4. Local-only branch

`EduardoShibukawa/hkit-livebench-fixes` is local and is the only branch with work that `main` genuinely lacks (three fix commits). It is being integrated separately (rebase onto `main` + gates), not covered by this triage.

## Reproduction

```bash
git log --oneline main..origin/EduardoShibukawa/e5-orchestrator
git diff --stat main..origin/EduardoShibukawa/e5-orchestrator
git cat-file -e main:data-ml/src/hkit_data/skills_mcp.py
git diff --numstat main..origin/EduardoShibukawa/egd-probe -- harness/egd_probe
git diff --stat main..origin/EduardoShibukawa/gauntlet-app
```
