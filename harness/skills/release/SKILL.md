---
name: release
description: "#release stage: immutable preprod -> prod promotion gated on verify_preprod Jaeger traces, deterministic rollback, and automatic feedback_ledger.jsonl recording."
---

# `#release` — promote preprod evidence to prod

This stage moves the **exact images preprod already verified** into `quellbrook-prod`. It never
rebuilds, retags by hand, or promotes a mutable name.

## Non-negotiables

- **Immutable tag/digest pinning.** `promote --tag <commit-sha-or-semver>` rejects `dev`, `latest`,
  empty and whitespace tags. Pass `--digest-map digests.json` (`{"quellbrook-chat": "sha256:…", …}`)
  to pin `@sha256` digests too. The images built for preprod are promoted as-is — **no rebuild**.
- **Mandatory preprod + Jaeger trace evidence.** `promote` refuses to run unless
  `.storage/preprod/verify-preprod.json` exists, has `passed: true`, contains **all nine** checks
  `PREPROD-HEALTH`, `PREPROD-UI-CSP`, `PREPROD-READ`, `PREPROD-INJECTION`, `PREPROD-HITL`,
  `ATR-T01`, `ATR-T02`, `ATR-T03`, `ATR-T04` each passed, and is younger than
  `--max-evidence-age-min` (default `120`). Regenerate it with `scripts/verify_preprod.py`; the
  `ATR-T01..T04` half is distributed Jaeger trace proof, not a YAML lint.
- **Feedback ledger gate.** `harness/scripts/reflect.py check --strict --ledger harness/governance/feedback_ledger.jsonl`
  must pass before any promotion.
- **Git cleanliness.** The worktree must be clean unless `--skip-git-clean` (or `--dry-run`).

## Promote

```bash
python scripts/release.py promote --tag "$(git rev-parse --short HEAD)" --digest-map .storage/releases/digests.json
python scripts/release.py promote --tag "$(git rev-parse --short HEAD)" --apply
```

Without `--apply` the stage rewrites `deploy/k8s/overlays/prod/kustomization.yaml` (`newTag` +
optional `digest`) and appends `release-history.jsonl`; it does not touch the cluster. With
`--apply` it runs `kubectl apply -k deploy/k8s/overlays/prod`, waits for the `quellbrook-chat` and
`quellbrook-toolbox` rollouts, then runs `scripts/verify_preprod.py` against prod
(`.storage/releases/verify-prod-<tag>.json`). Use `--dry-run` to see the record without writing.

The prod overlay stays at its baseline tag until an explicit promotion: `0.1.0` is the placeholder
the release job overwrites, never `latest`.

## Deterministic rollback

```bash
python scripts/release.py rollback --reason "prod health regression"
python scripts/release.py rollback --to-tag 0.1.0 --apply
```

`rollback` restores the `previous_images` captured by the latest `promote` record (tag **and**
digest) in `--prod-kustomization`, appends an `action: "rollback"` entry to the history, and — unless
`--skip-ledger`/`--dry-run` — appends a `reflect.py`-validated finding:

- `id: REL-ROLLBACK-<stamp>-<hex>`
- `session: release-rollback`
- `module: deploy/k8s/overlays/prod/kustomization.yaml`
- `root_cause_class: release_rollback`
- `fix_type: point_fix`
- `enforced_by: tests/test_release.py`
- `summary: rollback to <tag>: <reason>`

The entry is validated with `reflect.analyze_ledger` **before** it is written, so **three rollbacks
of the same module/class trip the `N >= 3` hotspot brake**: `reflect.py check --strict` starts failing
and the next `promote` is blocked until the release process itself is refactored. Use
`--skip-ledger` only for a deliberate, documented emergency.

## Status and revert rate

```bash
python scripts/release.py status          # or --json
python scripts/release.py history --json
```

`status` prints the pinned prod tags/digests, the latest preprod evidence summary and age, the last
release action, total promotes/rollbacks, and the **revert rate** (`rollbacks / promotes` as a
percentage). A revert rate above **0.5%** is flagged as an alert.
