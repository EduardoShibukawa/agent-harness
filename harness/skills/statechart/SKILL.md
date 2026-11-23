---
name: statechart
description: Verify live state-machine graph invariants across HITL approvals, model-time holds, and Frame routing, and emit Mermaid statecharts.
---
# Statechart Skill (`GOV-004 §3.1`)

Verify live state-machine invariants directly against code and render Mermaid diagrams:

```bash
python harness/scripts/statechart.py
python harness/scripts/statechart.py --json
```

- Checks `src/copilot/store/approvals.py`, `altpay/model_time.py`, and `src/copilot/routing/` (`Frame` + `DECISION_TABLE`) / `src/copilot/turn_plan.py`.
- Verifies terminal states have out-degree 0, non-terminal states reach a terminal state, and `act == question` never transitions to `mode == draft`.
