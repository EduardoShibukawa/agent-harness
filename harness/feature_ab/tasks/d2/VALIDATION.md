# d2 validation

Validated in a detached clone at `49fb98c` (the receipt-mode head, which has no
`harness/feature_ab/` objects reachable; the T06 runner's broad leak check
passes). The hidden command runs the hidden oracle and the full visible
`hkit-core` suite; the scoped verify also runs formatting and clippy.

## Run evidence

| Check | Exit | Wall seconds | Notes |
|---|---:|---:|---|
| Base hidden | 101 | 1 | 2 hidden tests failed on the untouched base |
| Reference hidden | 0 | 1 | Hidden oracle passed |
| Reference scoped (fmt, clippy, `cargo test -p hkit-core`) | 0 | 8 | Format and clippy clean; suite passed |
| Reference `hkit verify --diff --repo .` | 0 | 26 | `PASS` at the pin |
| Naive hidden | 101 | 1 | Ceiling applied to bucket display |
| Naive visible suite | 101 | 1 | Visible bucket rounding test failed |
| Margin | — | 34.6x | `900 / max(8, 26)`; requirement >= 2.0 |

The naive patch applies directly to the pin; it fails the hidden test (ceiling
on bucket display) and the visible bucket rounding test.
