---
name: verify
description: Run two-speed behavioral verification (Node DOM harness + web vitest --fast, or Orca browser --browser with 4 viewports and a pre-close diagnostic pack). Never verify UI behavior by grepping source text.
---
# Verify Skill (`GOV-004 §3.1`)

Run behavioral verification instead of source-text `grep`:

```bash
python harness/scripts/verify.py --fast
python harness/scripts/verify.py --browser --feature overview
python harness/scripts/verify.py --browser --base-url http://127.0.0.1:8000 \
  --screenshot-dir .storage/verify --json-out .storage/verify/report.json
```

- `--fast`: executes `tests/ui/test_ui_js.py` using Node's interactive `DOM_SHIM`
  (`click`/`input`/`disabled`/`requestSubmit`), **then** `make web-check` (tsc + biome + vitest for the
  React/Vite UI). No browser, in every `pytest`. A failure in either gate fails `--fast`.
- `--browser`: drives Orca's embedded browser through `harness/scripts/ui_smoke.py` against a real server.
  For the web UI (`UI_IMPL=web`), the smoke target runs with `--ui web`; the legacy DOM UI is the default.

## Flags

| Flag | Effect |
|---|---|
| `--feature <name>` | Isolate one scenario: `overview`, `tabs`, `blocks`, `approval`, `draft-it`, `chips`, `history`, `system`, `console`. |
| `--ui legacy\|web` | Choose the UI under test in `--browser` mode (`legacy` default; `web` needs `web/dist`, built by `make web-build`). |
| `--base-url <url>` | Verify a server you already run; skips `make run` / `make stop`. |
| `--screenshot-dir <dir>` | Directory for labeled screenshots. |
| `--audit-only` | Record structured audit findings without failing on non-blocking items. |
| `--json-out <path>` | Write the structured JSON summary for the validator/ledger. |

The React/Vite gates are also reachable directly: `make web-check` (tsc + biome + vitest) and
`make e2e-ui` (Playwright UI E2E; set `E2E_GREP=@shell` to run the shell smoke only). `make test-all`
and the pre-commit / pre-push / pre-merge hooks run `web-check` whenever staged files touch `web/`.

## 4 Viewports

Every `--browser` run captures `1440x900`, `1280x800`, `390x844`, and `375x812` so a layout that only
works at desktop width fails instead of shipping.

## Pre-close Failure Diagnostic Pack

On any failed assertion the CLI **before closing the tab** dumps:

- the accessibility `snapshot`,
- a labeled `screenshot` per viewport,
- the browser `console` log,
- the last 30 lines of `.server.log`.

Debug from that evidence — never from reading the source. When a defect class recurs, promote it to a
deterministic test/lint rule and record it in `harness/governance/feedback_ledger.jsonl`
(`python harness/scripts/reflect.py record`).
