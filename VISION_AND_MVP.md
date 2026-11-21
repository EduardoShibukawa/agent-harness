# Vision & MVP Roadmap (`MVP-0 → Visão Ideal`)

> **Guiding Principle (*Judgment, not volume*):** No crate, file, abstraction, or test is added "just in case." Every vertical slice is proved on two real repos:
> 1. **Use Case #1 (Dogfooding):** `~/orca/agent-harness` itself (Python/DuckDB now; Rust + Python + TS from `MVP-1`).
> 2. **Use Case #2 (Multi-Stack Benchmark):** `alti` (`/Users/shibuka/orca/workspaces/alti/grouper` — FastAPI + DuckDB/Parquet + SQLite + React/Playwright + Jaeger), read-only for Bronze mining and dedicated-worktree smoke testing.

## Horizon Progression

| Horizon | What Exists for Real | Explicit Non-Goals | Objective Graduation Trigger |
| :--- | :--- | :--- | :--- |
| **MVP-0** *(Evidence First)* | `~/orca/agent-harness` contracts/docs + minimal `data-ml/` Medallion (`Bronze RO → Silver redacted → Gold session_signals`) + `alti` Map/Reduce mining with deterministic citation verification + 1st `EpicReport`. | Zero Rust crates (`Cargo.toml`, `hkit-core`, `hkit-cli`); zero LSP daemon; zero TS adapters; zero Playwright UI L0–L3; zero `curator-bot`, `Laya`, or `ReleaseReport`. | Idempotent 2× Medallion, 0 canary secret leaks, 100% cited `alti` findings, ranked Top 3–5 pains (`user_harness` vs `alti_only`) + `MVP-0` `EpicReport` PASS. |
| **MVP-1** *(Minimal Dogfooded Core)* | Only 2 Rust crates (`hkit-core` Sans-IO + `hkit-cli` thin binary) + 3 thin TS host adapters (`~30–50 LOC` each): `hkit route`, `hkit verify --diff` + `hkit hook` (`blake3` receipt, circuit breaker 3×), `hkit attach/detach`. | No splitting into 8 crates; no LSP daemon; no UI L0–L3; no `mutmut`/`Stryker`; no `Laya`. | `hkit` dogfooded on `>= 3` real PRs in `agent-harness` + smoke-attached to an `alti` test worktree; hook `< 50ms`, zero false-positive blocks. |
| **V1** *(1 Slice per Proven Pain)* | Slices prioritized strictly by `MVP-0` findings & dogfooding friction: **V1-A** Warm LSP + `code-intel`; **V1-B** Layer verifiers (`verify_etl.py`, API/OTel, UI L0–L3); **V1-C** Anti-slop ratchet (`slop-baseline.json`). | No slice enters without proven pain from `MVP-0`/`MVP-1`. | `>= 30` real Gold sessions across both repos with cost & verification telemetry. |
| **V2** *(Self-Improvement Loop)* | Gold `module_health.parquet` (**Token Tax:** `tokens_per_change`, `files_read/edited`, `churn × defects`, `co_change_pairs`) + 1 personal `curator-bot` + `deslop` Draft PRs with before/after proof. | Zero auto-merge to `main`; bot never edits product repos unapproved. | `>= 2` measured improvement cycles + `>= 200` labeled `routing_outcomes`. |
| **Visão Ideal** | Local **Laya** (`escalate_only`) trained on `>= 200` real `routing_outcomes` + pluggable Language Packs (`rust`, `python`, `typescript`). | Never train ML without real outcomes; never ship unused packs. | Sustained reduction in `tokens_per_change` and defect escape rate. |
