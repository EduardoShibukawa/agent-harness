# H0 mini POC: one valid run_record from a real run

## What we did

Defined `schema.json` (run_record/1) and `measure.py`, which runs a real
acceptance command in the repo, captures its exit code and output hash, and
writes one record. The record validates against the schema with zero errors.

Run: `cargo fmt --all -- --check` → exit 0 → verdict `pass`.

## What worked

- All 13 required fields populated from a local run.
- Schema validates fail-closed (jsonschema Draft 2020-12).
- `record_id` derived from git SHA + attempt, so retries chain via `parent_record_id`.
- `artifacts` carry SHA-256 of real files.

## Gaps found (these are the real work)

1. **Cost is zero.** `tokens_in`, `tokens_out`, `usd` are placeholders. The
   record has no way to receive LLM usage from the agent that ran. The agent
   (or its shim) must emit usage into the record, or the record must be
   amended after the run. Decision needed: who writes cost?
2. **Agent and model are placeholders.** For a local run they are `hkit`/`none`.
   For a CI or Mac run they must come from the environment. No standard env
   var exists yet (`CAVACO_LOCAL_BASE_URL` is the only one in use).
3. **Output hash is weak.** `cargo fmt --check` is silent on success, so the
   hash is of an empty string. The hash only earns its keep for commands that
   print a result. Consider hashing the full receipt instead.
4. **Timestamps have second granularity.** Fine for a run, too coarse for a
   gate. Acceptable for v1.
5. **No parent chaining yet.** `parent_record_id` is null. Retry logic must
   set it.
6. **Schema is not in `schemas/`.** It lives in the experiment folder. It
   must move to `schemas/run_record.schema.json` and gain packaging in the
   wheel before anyone else can use it.

## What this proves

A run_record can be produced and validated from a real command in one
afternoon. The schema is small enough to read in one screen. The hard part is
not the schema — it is feeding it real cost and agent identity.

## Next (H0)

1. Move `schema.json` to `schemas/run_record.schema.json`.
2. Decide who writes cost: the agent shim, or a post-run amend step.
3. Add a writer to CI that emits one record per job.
4. Add `parent_record_id` chaining on retry.
5. Run the same POC on a failing command to confirm `verdict: fail` and
   `exit_code != 0` are captured honestly.
