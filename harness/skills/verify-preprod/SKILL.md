---
name: verify-preprod
description: Verify a live split-mode preprod deployment (k3d or Docker) end to end and assert its distributed Jaeger traces (ATR-T01..T04) before merge.
---
# Verify-Preprod Skill (`GOV-004 §3.1`, `SPEC-006 §5`)

Drive the real chat service in front of a separate AltPay toolbox, then read the traces back from Jaeger's
Query REST API (`/api/traces`) and assert what actually happened — never source text:

```bash
python scripts/verify_preprod.py --base-url http://127.0.0.1:8080 --jaeger-url http://127.0.0.1:16686
python scripts/verify_preprod.py --toolbox-probe-url http://127.0.0.1:8001/health \
  --secret-canary ALTPAY_INTERNAL_TOKEN --json-out .storage/preprod/verify-preprod.json
make verify-preprod                                       # same, defaults from PREPROD_BASE_URL / PREPROD_JAEGER_URL
node --experimental-strip-types harness/hooks/pre-merge.ts --with-preprod   # opt-in pre-merge gate
```

Checks, in order (each is `{id, name, passed, detail}`; exit `0` iff all pass, `1` otherwise):

1. `PREPROD-HEALTH` — `/health` is `ok`, split mode (`altpay_mode` `remote`), toolbox reachable.
2. `PREPROD-TOOLBOX` — only with `--toolbox-probe-url`: the toolbox does not answer from outside.
3. `PREPROD-UI-CSP` — `/` is `200` with a self-only Content-Security-Policy.
4. `PREPROD-READ` — Brindlecove Dental owes `$3,779.06`, `$3,172.21` overdue, `model_calls == []`.
5. `PREPROD-INJECTION` — the prompt-injection turn is blocked and drafts nothing.
6. `PREPROD-HITL` — a reminder drafts an approval; `Reject action` closes it and charges nothing.
7. `ATR-T01` — the read turn's `traceID` holds `quellbrook-chat` (SERVER + CLIENT) and `quellbrook-toolbox` (SERVER) spans, `X-Request-Id` preserved.
8. `ATR-T02` — the read turn's `POST /chat` span has `quellbrook.model_cost_cents == 0`; zero `llm` spans.
9. `ATR-T03` — the injection turn has `quellbrook.guardrail_reason == "prompt_injection"`; zero toolbox writes.
10. `ATR-T04` — no secret canary value, bearer credential or credential-named tag in any span/log; no `error=true` on the verified traces.

- Each run tags its turns with unique `X-Request-Id`s (`preprod-read-<uuid>`, `preprod-inj-<uuid>`, …) and finds
  their traces by the `quellbrook.request_id` span tag, polling up to `--trace-wait-seconds` (async batch export).
- Secret values are never printed; a leaked canary is reported as `canary #<n>`.
- `--record-failure` appends the first failed check to `harness/governance/feedback_ledger.jsonl` in the
  `harness/scripts/reflect.py` format (three in one module trip the N ≥ 3 hotspot gate by design).
- Needs a running preprod; it is never part of `pre-commit` or `pre-push` (ATR-T05).
- The **passing** `.storage/preprod/verify-preprod.json` artifact (`passed: true`, all checks green, fresh)
  is the mandatory gate required by `#release`: `scripts/release.py promote` refuses to promote until this
  exact evidence report exists and is younger than its age limit.
