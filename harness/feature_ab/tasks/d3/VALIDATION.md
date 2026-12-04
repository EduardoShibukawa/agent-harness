# d3 validation

Validated in a clone at `a471c78` (the fixture pin, which has no
`harness/feature_ab/` objects reachable, so the broad leak check passes). The
hidden command runs the hidden oracle in `fixtures/kinetix/tests/` and the full
visible `bun test fixtures/kinetix/tests/` suite.

## Run evidence

| Check | Exit | Wall seconds | Notes |
|---|---:|---:|---|
| Base visible suite | 0 | 0.01 | 7 tests passed on the untouched fixture |
| Base hidden | 1 | 0.01 | 0 pass, 6 fail (`columnCapacity` absent) |
| Reference visible | 0 | 0.04 | 7 tests passed |
| Reference hidden | 0 | 0.01 | 6 tests passed (limits, refusal, persistence, board header) |
| Reference `hkit verify --diff --repo .` | 0 | 89 | `PASS [blake3:93297b33e34c]` |
| Naive visible | 1 | 0.06 | 5 pass, 2 fail (a `done` move is blocked and listeners do not run) |
| Naive hidden | 1 | 0.01 | 2 pass, 4 fail (every column gets limit 3) |
| Margin | — | 10.1x | `900 / max(0.01, 89)`; requirement >= 2.0 |

The naive patch applies directly to the pin and is the plausible first attempt:
it gives every column a default WIP limit of 3. Since the seed `done` column
already holds 3 cards, it blocks moves to `done`, breaking the existing visible
test `moveTask moves a card between columns and updates counters`, and it
reports a limit for `backlog`/`done` in the hidden oracle.
