# ADR-H04: Verification UX, SHA-Bound Receipts, and Subtraction-First Anti-Slop

- **Status:** Accepted
- **Context:** Empirical evidence shows local verification MCP servers bloat context, green-log dumps waste tokens, and agents engage in *Guard-and-Go*, *Over-Mocking*, and *Building-to-the-Test* without external receipts and subtraction review.
- **Decision:**
  1. Prefer thin CLI verification + SHA/tree-hash-bound receipts over local verification MCP tools.
  2. Require a `<= 10`-line **Design Gate** before implementation and a **Subtraction-First** audit (Gate 0/1/2) by an independent cross-model validator in a clean context.
  3. Apply Default-FAIL anti-gaming scoring: `UNKNOWN` never drops from the denominator (`[S_min, S_max]`), P0 failure caps `effective_score <= 49.0`, and P0 unknown caps `<= 59.0`.
- **Consequences:** Every task and epic is judged by falsifiable behavioral evidence and net architectural simplicity.
