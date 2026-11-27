---
name: hkit-release
description: Use when finalizing an approved EpicReport and passing the stop gate for a clean commit.
---

# Release — Clean Commit, EpicReport, Stop-Gate Approval

## 1. Precondition: all slices approved
- Every worker `worker_result` has `status == DONE` with a commit SHA and passing evidence.
- Every reviewer `validation_verdict` has `verdict == PASS` (no open P0/error findings).

## 2. Build the EpicReport
- Score with `hkit_data.reporting` (EpicReport scorecard); validate against `schemas/epic_report.schema.json`.
- Attach TaskReport receipts; `evidence_coverage >= 0.80`, no `P0` failures/unknowns.

## 3. Full verification ladder (re-run clean)
```
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q
cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q
hkit verify --diff --ratchet --layer all
hkit hook stop
```

## 4. Stop-gate approval
- `hkit hook stop` must allow; any deny (tampered receipt, stale tree, denial breaker) blocks release.
- Confirm zero secrets/PII and zero `.storage/` artifacts staged: `git status --short`.

## 5. Clean commit
- Commit message `feat(w8.N): ...`; never `--no-verify`.
- Emit the resulting SHA in an orchestrator `worker_result` validated against `schemas/worker_result.schema.json`.
