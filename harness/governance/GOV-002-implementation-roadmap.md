---
type: Governance
id: GOV-002
title: Implementation Roadmap, AI Engineering Methodology, and Repository Structure
description: 5-stage implementation plan linked across our Open Knowledge Format (OKF) graph of PRDs, SPECs, ATRs, and ADRs.
tags: [governance, roadmap, implementation-plan, ai-methodology, repository-structure]
related:
  - harness/governance/GOV-001-grill-me-decisions.md
  - docs/atrs/ATR-001-medallion-data-gates.md
  - docs/atrs/ATR-002-altpay-api-and-budget-gates.md
  - docs/atrs/ATR-003-hybrid-rag-eval-gates.md
  - docs/atrs/ATR-004-chaos-load-and-ops-gates.md
updated: 2026-11-20T01:30:00-03:00
---

# GOV-002 — Implementation Roadmap & AI-Assisted Engineering Methodology

---

## 1. AI-Assisted Engineering Workflow (OKF Spec-Driven Development)
Rather than generating application code blindly, our AI-assisted workflow follows 4 auditable stages:
1. **Deterministic Data Profiling:** Exploratory scripts audited 100% of the anomalies in `data/` ([DAT-001](../datasets/DAT-001-raw-exports-audit.md)).
2. **Interactive Alignment (Grill-Me):** Architectural and product trade-offs were explicitly locked in [GOV-001](GOV-001-grill-me-decisions.md).
3. **Open Knowledge Format (OKF) Knowledge Graph:** Modular documentation across `concepts/`, `datasets/`, `prds/`, `specs/`, `atrs/`, and `adr/` serves **both** as the engineering specification and as the runtime knowledge graph indexed by the **lexical RAG** engine.
4. **Gate-Driven Implementation:** Each stage is verified against its automated test suite in `docs/atrs/` before advancing.

---

## 2. 5-Stage Construction Sequence

| Stage | Target Bounded Context / Modules | Input Specifications | Exit Quality Gate (ATR) |
| :---: | :--- | :--- | :--- |
| **1** | `etl/pipeline.py` & `src/receivables/repository.py` (Query Context) | [SPEC-001](../specs/SPEC-001-medallion-data-pipeline.md), [DAT-002](../datasets/DAT-002-medallion-schemas-and-lineage.md) | [ATR-001](../atrs/ATR-001-medallion-data-gates.md) (`tests/integration/test_medallion.py`) |
| **2** | `altpay/` (`engine.py` facade over `mechanisms/`, `clock.py`, `fatigue.py`, `model_time.py`; `router.py`, `client.py`, `tool_manifest.py`, `app.py`, `simulator.py`), `altpay/infrastructure/` (`database.py`, `ledger.py`, `gold_store.py`) and the shared leaves in `common/` (Command Context) | [SPEC-002](../specs/SPEC-002-oltp-ledger-and-ddia-state.md), [SPEC-003](../specs/SPEC-003-fake-altpay-api-and-simulator.md) | [ATR-002](../atrs/ATR-002-altpay-api-and-budget-gates.md) (`tests/integration/test_altpay_rules.py`) |
| **3** | `src/knowledge/` (`playbook_kb.py`, `retriever.py` — Read-Only) & the `src/copilot/` package (the orchestrator `agent.py` and the modules it uses) | [SPEC-004](../specs/SPEC-004-hybrid-rag-and-chat-service.md), [SPEC-005](../specs/SPEC-005-security-and-collector-ui.md) | [ATR-003](../atrs/ATR-003-hybrid-rag-eval-gates.md) (`tests/integration/test_evals.py`) |
| **4** | `src/copilot/app.py`, `src/copilot/ui/index.html`, `src/main.py`, `Makefile`, `mise.toml`, `Dockerfile` (multi-stage container build), `docker-compose.yml` | [PRD-003](../prds/PRD-003-collector-assistant-and-workspace.md), [SPEC-005](../specs/SPEC-005-security-and-collector-ui.md) | [ATR-004](../atrs/ATR-004-chaos-load-and-ops-gates.md) (`ATR-O01`: `make run` / `make stop`) |
| **5** | `tests/chaos/test_chaos.py`, `tests/chaos/test_load.py` & `README.md` | All OKF documents in `docs/` | [ATR-004](../atrs/ATR-004-chaos-load-and-ops-gates.md) (`make test-chaos`, `make test-load`) |
