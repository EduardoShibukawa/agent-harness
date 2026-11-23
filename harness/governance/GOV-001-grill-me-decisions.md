---
type: Governance
id: GOV-001
title: Architecture & Product Alignment Record (Grill-Me Decisions)
description: Record of the 9 structural engineering and product decisions locked in prior to implementation.
tags: [governance, grill-me, decisions, ai-workflow]
related:
  - harness/governance/GOV-002-implementation-roadmap.md
  - docs/adr/ADR-001-medallion-duckdb-parquet-lakehouse.md
  - docs/adr/ADR-002-oltp-ledger-and-ddia-transactions.md
  - docs/adr/ADR-003-hybrid-rag-and-llm-budget-optimization.md
  - docs/adr/ADR-004-security-tenant-isolation-and-prompt-injection.md
  - docs/adr/ADR-005-altpay-simulation-and-product-economics.md
updated: 2026-11-18T13:54:40-03:00
---

# GOV-001 — Architecture & Product Alignment Record (Grill-Me Decisions)

| # | Decision Topic | Approved Choice | Formal Artifact |
| :-: | :--- | :--- | :--- |
| **1** | Backend Stack & Local Execution (`make run`) | **Option A:** Python 3.11+ with FastAPI + DuckDB (Parquet across Bronze/Silver/Gold) + SQLite WAL (OLTP Ledger). | [ADR-001](../adr/ADR-001-medallion-duckdb-parquet-lakehouse.md), [ADR-002](../adr/ADR-002-oltp-ledger-and-ddia-transactions.md) |
| **2** | LLM Provider & Secret Management (`.env`) | **Multi-Provider configurable via `.env`** (zero hardcoded API keys) + **Deterministic Fallback Engine** for zero-config test/CI runs. | [ADR-003](../adr/ADR-003-hybrid-rag-and-llm-budget-optimization.md), [SPEC-005](../specs/SPEC-005-security-and-collector-ui.md) |
| **3** | Duplicate Customer Resolution (*Larchmere Pharmacy*) | **Option A:** Consolidate under `cus_9s4z52va` in Silver/Gold (200 active customers) and maintain a transparent alias for `cus_iccaubcu`. | [SPEC-001](../specs/SPEC-001-medallion-data-pipeline.md), [ATR-001](../atrs/ATR-001-medallion-data-gates.md) |
| **4** | Chargebacks & Refunds (`outstanding` vs `settlement`) | **Option A:** Follow the literal `meta.json` formula for `outstanding`/`overdue` and surface explicit `refund`/`chargeback` flags in the Gold layer. | [CON-001](../concepts/CON-001-financial-definitions-and-aging.md), [DAT-002](../datasets/DAT-002-medallion-schemas-and-lineage.md) |
| **5** | Simulated Virtual Clock (`as_of = 2031-03-31`) | **Option A:** Initialize at `2031-03-31T14:00:00Z` (exercising open Eastern/Central windows and closed Pacific/Mountain windows) + clock control API. | [ADR-005](../adr/ADR-005-altpay-simulation-and-product-economics.md), [SPEC-003](../specs/SPEC-003-fake-altpay-api-and-simulator.md) |
| **6** | Pre-`2031-03-31` Touch History | **Option A:** Deterministic seeding (`seed: 7319`) derived from `email_bounced_at` and `due_date` (`standard` reminder schedule, last 3 per open invoice, outcome `ignored`); `collection_stage` is not used (ADR-005). | [SPEC-002](../specs/SPEC-002-oltp-ledger-and-ddia-state.md) |
| **7** | Assistant Autonomy Level (`/chat`) | **Human-in-the-Loop (HITL) Approval + Question Guardrail:** Policy/how-to questions receive read-only Gold tools only; all external/write actions stage a `pending_approval` draft with compliance routing and execute only after explicit human confirmation. | [PRD-003](../prds/PRD-003-collector-assistant-and-workspace.md), [SPEC-004](../specs/SPEC-004-hybrid-rag-and-chat-service.md) |
| **8** | Cross-Customer / Homonym Queries (*BRINDLECOVE Dental Group*) | **Option A:** Strict tenant balance isolation per `X-Customer-Id` paired with safe homonym disambiguation (`cus_39d8g8ea`). | [ADR-004](../adr/ADR-004-security-tenant-isolation-and-prompt-injection.md), [ATR-003](../atrs/ATR-003-hybrid-rag-eval-gates.md) |
| **9** | Collector Workspace UI | **Option A:** Fast Single-Page App served by FastAPI featuring Customer 360 Gold metrics, live $500 budget meter, virtual clock controls, and interactive chat. | [SPEC-005](../specs/SPEC-005-security-and-collector-ui.md) |
