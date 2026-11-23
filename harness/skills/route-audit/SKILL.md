---
name: route-audit
description: Inspect the routing Frame (act, referent, topic, mode, confidence, top-2, slots, collisions), the matched decision-table row, and EN/PT parity.
---
# Route-Audit Skill (`GOV-004 §3.1`, round 11b)

Audit parse-once routing (`routing.understand()` -> `Frame` -> `routing.decide()` -> `TurnPlan`, ADR-007):

```bash
python scripts/route_audit.py "What is the standard reminder schedule?"
python scripts/route_audit.py --en "What do they owe?" --pt "Quanto eles devem?"
python scripts/route_frame.py --in phrases.csv --out routes.csv   # phrase,signal -> phrase,signal,mode,topic
```

- Prints the `Frame(act, referent, topic, mode, confidence, alternatives)` and its slots, the matched decision-table row, the
  resulting `TurnPlan`, and semantic collisions / ambiguity / parity status.
