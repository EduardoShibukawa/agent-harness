---
type: Report
title: T00 — Foreign-Stack Fixture Measurement (Go)
date: 2026-12-06
status: measured
related:
  - docs/specs/SPEC-H44-project-bootstrap-and-project-scope.md
  - docs/architecture/ARQ-H02-project-archetype-intent.md
---

# T00 — Foreign-Stack Fixture Measurement (Go)

SPEC-H44 rev. 4 requires the failure to be measured before any code changes. This report is that measurement: no Rust, Python or schema file was edited.

## Fixture

Path outside the tree: `/tmp/hkit-go-fixture` (git-initialised, not committed).

```text
go.mod              module example.com/fixture, go 1.22
main.go             func Add(a, b int) int
main_test.go        TestAdd (passing)
harness.yaml        version: 1 / project_name: go-fixture / stacks: [go] / quota_threshold_pct: 90
packs/go.json       language go, extensions [.go], verify_commands ["go test ./..."],
                    manifests [go.mod], outcome_counting "exit_code"
```

`outcome_counting` and `manifests` are unknown to `LanguagePack` today, but that struct has no `deny_unknown_fields`, so the pack loads and the fixture exercises the real code path rather than a hypothetical one.

Binary: every probe was run twice — once with the installed `~/.local/bin/hkit` (0.1.0, `11ce61ce0106`) and once with `target/release/hkit` built from the worktree at `e75d156`. Output and exit codes were identical; the table below is the HEAD build.

## Baseline

```text
$ go test ./...
ok  	example.com/fixture	0.209s
```

Note the shape: `ok <pkg> <duration>`. There is no `passed` counter, which is G4's premise.

## Probes

| # | Command | Exit | Output |
|---|---|---|---|
| 1 | `hkit verify --repo .` with `stacks: [go]` | 1 | `FAIL [HG-CONFIG-INVALID] unknown stack 'go'; expected one of rust, python, typescript` |
| 2 | `hkit verify --repo . --layer contract` | 1 | same `HG-CONFIG-INVALID` |
| 3 | `hkit verify --repo .` with no `stacks` key | 1 | `FAIL [no-stack] no manifest in /private/tmp/hkit-go-fixture` |
| 4 | `hkit verify --repo .` with `stacks: [rust]` and `packs/` holding only `go.json` | 1 | `FAIL [blake3:9791cd3d3a94]` / `verification failed without diagnostic output` |

## What this establishes

- **G1 is the first blocker, ahead of every pack concern.** `parse_harness_config` rejects `go` before `load_active_packs` runs, so the six-conflict list in SPEC-H44 §2 is ordered correctly and T01 must start with the schema/parser pair.
- **The rev. 1 `--layer contract` shortcut was not merely evasive; it would also have failed here** (probe 2). The evasive-AC finding stands, but the shortcut does not hide this particular defect — it hides the *next* one.
- **G3 and G6 are real, not theoretical.** Probe 4 is a repository whose `packs/` directory contains only `go.json`: the built-in `rust` pack is gone, `stacks: [rust]` is therefore skipped by the silent `continue`, and the run ends in a generic failure with no diagnostic. Nothing in the output names the missing pack.
- **G4 is evidenced by the baseline**, not asserted: `go test` reports `ok`, and `count_test_outcomes` has no line to parse.
- **G5 is not measured here.** The fixture is not a polyglot repo and `--diff` was not exercised; AC-4 remains the check for it.

## Consequence for T01

AC-1's expected failure sequence on this fixture is: `HG-CONFIG-INVALID` (probe 1) → after the schema/parser change, pack resolution and counting (probes 3–4 paths) → green. The fixture must be re-run, unmodified, after T01 and the receipt cited here.

The stale-binary question is closed: the same four probes were replayed against a release build of the current worktree and produced byte-identical stderr and exit codes.

## Reproduction

```bash
# fixture construction is in the conversation that produced this report; the three probes:
cd /tmp/hkit-go-fixture && hkit verify --repo .                       # probe 1
hkit verify --repo . --layer contract                                 # probe 2
printf 'version: 1\nproject_name: go-fixture\nquota_threshold_pct: 90\n' > harness.yaml
hkit verify --repo .                                                  # probe 3
```

## Evidence provenance

The commands above were run in an agentsview-tracked session (`freebuff:sixgill:2026-12-07T00-27-21.895Z`, cwd `/Users/shibuka/orca/workspaces/agent-harness/sixgill`). `agentsview session search` indexes both tool inputs and tool results with `tool_name` and `ordinal`, so a later verifier can re-read the exact invocation rather than trust this table. No ordinal is cited here because the report was written before the archive revision containing these calls was resolved — that is a deliberate omission, not a claim of provenance.
