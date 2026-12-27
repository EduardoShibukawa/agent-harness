# Mini POC: replay baseline

## Concept
A baseline run_record captures a task + verdict at a given SHA.
Re-executing the same task after a harness change and comparing
verdicts proves whether the change actually fixed the problem.
This is the effect metric (field 3): not 'did tests pass' but
'did the defect disappear from the traces'.

## Baseline record
- record_id: rr-2026-12-27-replay-001
- verdict: fail
- reason: flag not implemented; argparse rejects --min-accuracy (exit 2)

## Re-execution
- Before (no fix): fail (score=0.0)
- After (with fix): pass (score=1.0)

## Conclusion
IMPROVED

## What this proves
- A run_record can serve as a golden input (task + context).
- Re-executing the same task after a change and comparing verdicts
  gives a concrete effect metric.
- parent_record_id links the before/after for traceability.

## What this does not prove
- The baseline record is hand-written, not captured from a real run.
- Cost (tokens) is not measured (no LLM involved).
- Only one task is replayed. A real benchmark needs N canonical tasks.
- True replay (deterministic) is impossible; this is re-execution.
