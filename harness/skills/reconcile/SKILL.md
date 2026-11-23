---
name: reconcile
description: Recompute headline financial figures directly from read-only data/*.csv with independent SQL and run 200-customer invariants.
---
# Reconcile Skill (`GOV-004 §3.1`)

Independent raw-to-Gold reconciliation oracle (`ATR-001`) + 200-customer invariant sweep:

```bash
python scripts/reconcile_raw.py
pytest -q tests/integration/test_reconcile_raw.py tests/property/test_all_customers_invariants.py
```

- Reads `data/*.csv` read-only (`ATR-D01`).
- Exits non-zero if any figure disagrees with `.storage/medallion/gold/*.parquet`.
