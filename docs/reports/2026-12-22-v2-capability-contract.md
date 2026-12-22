# V2 Capability Contract (as implemented 2026-12-22)

## Implemented and verified

- hkit dogfood: `hkit verify --format json`, `hkit metrics`, `hkit doctor`, `hkit hook`, `hkit route`. Verified on python fixture (PASS, tests_run>0).
- Workshop demo: `mix workshop.demo --fixture <repo>` runs intent->design->judge->task->runner->fast_check->verify->AC->escalation->answer->PR. Verified: stopped_at=null, span_completeness=100.
- Intake: `Workshop.Intake.Trigger.normalize`, `Align.approve` (owner-only), `Queue` (file-backed, idempotent, mark_picked).
- Inbox: `Workshop.Inbox` open/answer/cancel/expire with owner and expiry checks; `Store` append/read/list/find/update with cursor.
- Server: Unix socket dispatch for intake.* and inbox.* including cancel/expire/wait_free (non-blocking).
- Memory: `Workshop.Memory` OKF bundle render/parse, file storage backend, session/project/user scopes.
- Decision ladder: `Workshop.Decision.Ladder` chains layers + audit (classifier/jev/llm are stubs).
- Observability: trace spans, event log, metrics recompute.

## Stubs / pending (not complete)

- SPEC-H76 T03-T05: plan review diff (partial), autonomy runner stages (partial), decision ladder wiring.
- SPEC-H77: classifier, JEV/Cleff judge, LLM last-resort are stubs.
- SPEC-H78 T02-T05: session memory lifecycle, project/user roots, promotion pipeline, export/import/retention.
- SPEC-H62/H64/H65/H67/H68/H71: pending (CI/CD, risk review, agent runtime/comm/goal loop).
- Agent.Memory: simple notes file only (not OKF).

## Minimum verified V2 workflow

1. Create a fixture repo with a manifest (pyproject.toml) and harness.yaml.
2. Run `mix workshop.demo --fixture <repo>`.
3. Expect `stopped_at=null`, `verify.verdict=PASS`, `span_completeness=100`.

## Boundaries

- Plan review with annotations: not wired to UI; diff function exists.
- Autonomy runner: accepts stages but not driven by server.
- Memory promotion/retention: not implemented.
- Classifier/JEV/LLM ladder layers: stubs, fail through to LLM.

## Conclusion

V2 is partially implemented. The verified slice is: hkit dogfood + workshop demo + intake/inbox + memory T01. Broader V2 capabilities are tracked as gaps, not complete.
