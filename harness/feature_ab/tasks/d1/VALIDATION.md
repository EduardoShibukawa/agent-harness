# d1 validation

Validated in a detached clone at `49fb98c` (the receipt-mode head, which has no
`harness/feature_ab/` objects reachable; the T06 runner's broad leak check
passes). The hidden command always runs the hidden behavior test and the
complete visible `harness/tests/` suite.

## Run evidence

| Check | Exit | Wall seconds | Notes |
|---|---:|---:|---|
| Base hidden | 2 | 1 | Hidden test cannot import `spread_metrics` (collection error) |
| Reference hidden | 0 | 1 | 6 hidden tests passed |
| Reference scoped (`ruff format`, `ruff check`, `pytest harness/tests/`) | 0 | 5 | format clean, lint clean, 141 visible tests passed |
| Reference `hkit verify --diff --repo .` | 0 | 59 | `PASS [blake3:b57e4cd46438]` |
| Naive hidden | 1 | 1 | Wrong output shape + exclusive quartiles |
| Naive scoped | 1 | 1 | Visible inclusive-IQR contract fails |
| Margin | — | 15.25x | `900 / max(5, 59)`; requirement >= 2.0 |

The naive implementation uses the wrong (nested) output shape and exclusive
quartiles. It fails the hidden behavior test (per-key shape + inclusive IQR) and
the visible inclusive-IQR contract.
