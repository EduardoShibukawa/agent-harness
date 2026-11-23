---
name: reflect
description: Mine, record, check, and aggregate the append-only SDLC feedback ledger (N >= 3 hotspot gate).
---
# Reflect Skill (`GOV-004 §3.1`)

Manage `harness/governance/feedback_ledger.jsonl`:

```bash
python harness/scripts/reflect.py check
python harness/scripts/reflect.py dream
python harness/scripts/reflect.py mine
python harness/scripts/reflect.py record --id <ID> --module <PATH> --root-cause <CLASS> --fix-type <TYPE> --enforced-by <TEST> --summary <TEXT>
```

- `check` verifies schema, `enforced_by` target existence, and enforces the deterministic **N >= 3** hotspot gate.
