# SPEC-P2-4 — Advisory catalog (minimal)

## Purpose
Define which `HG-*` advisories are **toggleable** via the `features:` block
(`context_economy`, `anti_loop`, `completion_proof`, `sdlc_discipline`,
`code_quality`) versus non-toggleable groups (safety, verify, ETL, UI).

## Classification rules
- **Toggleable (5 groups):** advisories that gate agent behavior and are
  measured by the feature-value study. Listed in `harness.yaml` `features:`.
  - `context_economy` — context budget / hint delivery.
  - `anti_loop` — repeated read/write circuit breaker.
  - `completion_proof` — stop receipt / verdict gate.
  - `sdlc_discipline` — SDLC hygiene (commit/verify chains).
  - `code_quality` — post-edit quality checks.
- **Safety (never toggleable):** `HG-BRONZE-*`, `HG-SECRET-*`,
  `HG-LAYER-*-LEAK`, `HG-CONFIG-INVALID`, `HG-BRONZE-OS-*`.
- **Verify (never toggleable):** all `HG-VERIFY-*`, `HG-RATCHET-*`,
  `HG-FMT-*`, `HG-CLIPPY-*`, `HG-TEST-*`, `HG-PACK-*`.
- **ETL (never toggleable):** `HG-LAYER-ETL-*`, `HG-CURATE-*`.
- **UI (never toggleable):** `HG-UI-*`, `HG-DOM-*`.
- **Informational (no gate):** entries in `feature_catalog.json`
  `informational` list (`HG-*-OK`, `HG-PRE-OK`, etc.).

## Cataloging status
- `crates/hkit-core/src/feature_catalog.json` already carries `group` and
  `toggleable` per feature. Uncataloged `HG-*` ids found by grep should be
  added with the appropriate group and `toggleable: false` unless they belong to
  one of the 5 toggleable groups.
- Follow-up: run `grep -rho 'HG-[A-Z0-9-]*'` and diff against catalog `rule_ids`.
EOF
echo done