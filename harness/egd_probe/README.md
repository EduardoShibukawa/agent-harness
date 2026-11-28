# EGD Probe — Example-Guided Development vs. Baselines

**Design Gate (2026-11-28)**

- **Target:** compare CONTROL vs the EGD umbrella practices (TDD/BDD/ATDD/SbE)
  plus a generic examples-first variant and a beyond-examples extension, on
  quality, active tokens and wall time.
- **Files:** this directory only (`<= 8` files); all writes under `.storage/harness/egd_probe/` and disposable git worktrees. Nothing in Bronze/core/schemas/packs/bots.
- **Non-Goals:** no Rust core changes, no new network code (reuses `opencode run`), no commits, no edits to verifiers/judges.
- **Plan:** one domain task; each approach gets a different *process prompt*; same model/budget/seed; agent edits a fresh worktree; hidden pytest suite grades correctness; `opencode --format json` supplies tokens/latency.

## The article

[cucumber.io — Example-guided development](https://cucumber.io/blog/bdd/example-guided-development/)
(Matt Wynne, 2019). Core claim: TDD / BDD / ATDD / Specification-by-Example
are one practice seen from different angles — (1) express understanding as
executable examples, (2) write them before the code and let feedback guide it,
(3) involve domain experts. The post's most interesting passage is Nat Pryce's:
fuzz/property/metamorphic tests also "guide" development but aren't centered on
a single example — so the useful abstraction is *specification-first*, of which
an example is one instance.

[Medium — Example-Guided, A Brief History](https://medium.com/@JoshuaKerievsky/example-guided-a-brief-history-f004ca19a96f)
(Joshua Kerievsky, 14 Aug 2019). The companion first-hand account: Kerievsky
coined **Storytest-Driven Development (SDD)** ~2000 (an *outside-in*,
feature-level TDD; ATDD is "simply a different name for SDD") and credits
Daniel Terhorst-North with the *example-guided* term (26 Dec 2018 tweet; he
later preferred *Development* because *Design* can read as planning-only).
He lists the same family — TDD, EDD, SDD, ATDD, BDD, Specification by Example
(coined by Fowler, popularised by Adzic) — explicitly noting they "use different
words" for essentially the same example-guided work. Crucially, he also records
the **cost caveat**: "I became far more judicious in the automation of examples"
after practitioners (Shore, Belshee, Hill, Marick) flagged the hidden costs of
feature-level automation. That is exactly the tradeoff this probe measures: the
ritual's benefit vs. its ~2x token/time overhead.

On grading: *Your LLM Judge Is Hallucinating Too* — talk by Brian Kennedy
(ZoomInfo, Agent Teams). A second-model judge approved an agent's claim that
it "scheduled an email" when the tool receipts showed the create failed and no
send tool even existed. On 500 hand-checked production steps the judge was right
only **65%** of the time and wrongly accepted 118 steps (>1 in 4 of its
acceptances); a "looks done?" verdict trusted the agent's story over the
receipts. The fix was to replace one big generative question with a short list of
small yes/no questions answerable from the receipts (a type decision model,
shipped in shadow mode): on 37k shadow decisions it caught 623/728 clear tool
failures vs. the LLM judge's 294, and caught the repeated fake-email step 876
times vs. 1. This probe's quality metric is that prescription already: a
deterministic hidden pytest suite counts tests that actually executed and
passed — we never ask an LLM "is this correct?" — and `tests_executed > 0` is
fail-closed. The caution is for any future *process-fidelity* judge: it must be
evidence-based and shadow-validated against the suite, never "did it do TDD?".

## The approaches — and the honest hierarchy

The article's central point is that **TDD, BDD, ATDD and Specification by
Example are one umbrella practice (EGD)** — "almost indistinguishable from
each other" when done well. They are NOT sibling techniques to be pitted
against `egd`. The honest comparison is therefore by *level*, not a flat race:

| level | arms | what it tests |
|-------|------|---------------|
| **CONTROL** | `baseline` | no examples-first ritual — implement the spec directly |
| **EGD umbrella — human rituals** | `tdd`, `bdd`, `atdd`, `sbe`, `egd` | the article's family: examples written first, feedback guides code; only the *ritual* differs |
| **EGD umbrella — agent-adapted** | `egd_agent` | same 3 big ideas, but ONE spec (examples+acceptance+invariants) then one implementation pass — no staged ceremony |
| **Beyond examples** | `property` | Pryce's extension: fuzz/metamorphic/property tests written first, not centred on specific examples |

The most important adaptation for an LLM: the four named practices are
**human-team coordination rituals** (Gherkin for stakeholders, face-to-face
acceptance negotiation, red-green-refactor one step at a time). For a single
agent those ceremony costs are pure overhead — the data shows the family uses
~2x tokens/time for the same quality as control. What survives is the 3 big
ideas, so `egd_agent` writes ONE spec (worked examples + acceptance criteria +
invariants) first, runs it once to see it fail, then implements in a single
pass. This tests whether dropping the ceremony keeps the quality benefit.

Within the EGD family, the arms are the four practices the article names plus
one generic variant:

| id | prompt shape | maps to |
|----|--------------|---------|
| `tdd` | write unit tests first, then implement to make them pass | TDD (the named practice) |
| `bdd` | write Given/When/Then scenarios first, then implement | BDD / Gherkin (the named practice) |
| `atdd` | agree an acceptance criteria checklist with the "domain expert", executable as pytest, then implement | ATDD (the named practice) |
| `sbe` | agree examples with the "domain expert" fixture, table-drive them, then implement | Specification by Example (the named practice) |
| `egd` | concrete executable examples first, guide implementation one at a time (no Gherkin / acceptance table / property ritual) | the umbrella made concrete — a generic instance, not the parent |
| `egd_agent` | write ONE spec file with examples + acceptance criteria + invariants, run it once to see it fail, implement in one pass | same 3 big ideas, ceremony dropped for a single LLM agent |

The `property` arm is NOT EGD proper: the article is non-committal on whether
Pryce's fuzz/property approach still fits the name. `baseline` is the control.
`report.py` prints a **by-level** table first, then per-approach detail.

## Three domains (fairness controls)

| domain | task | hidden suite |
|---|---|---|
| `simple` | `classify_aging(days) -> bucket` (4 rules, 14 boundary tests) | `hidden_test_aging.py` |
| `complex` | `compute_invoice(base, days, vip, coupon, today)` — coupon %, late-fee tiers, VIP interaction, banker's rounding, min-charge, cap | `hidden_test_billing.py` (oracle grid, ~774 tests) |
| `feature` | stateful subscription billing: `BillingEngine` + `next_date` — anchor-day drift (Jan31->Feb28->Mar31), idempotency keys, `past_due` 10% fee, `first_only` coupons, proration, yearly clamp, state machine | `hidden_test_billing_feature.py` (independent oracle, 368 tests) |

EGD family completeness: the article names exactly four practices (TDD, BDD,
ATDD, SbE). All four now have an arm; `atdd` was added after the earlier
simple/complex batches, so those two domains have 6 arms and `feature` will
have 7 once the batch is re-run with the new arm.

Only the process prompt varies *within* a domain; spec, model, timeout and
hidden suite are identical across arms. The simple domain is deliberately
trivial to expose the ceiling effect; the complex domain adds interacting
rules; the **feature** domain adds state, time and anchor drift so that
"exemplos pinam, suíte generaliza" can finally discriminate quality — the
worked examples pin a few cases while the hidden suite generalizes to unseen
combinations and stateful sequences under a fixed oracle. Run with
`--domain simple|complex|feature`; results land in `results.json` /
`results_complex.json` / `results_feature.json`.

Each approach receives the *same* domain spec and the *same* hidden-test grader.
Only the required process differs. This isolates the **process** as the variable.

## Fairness controls

- Same model (`--model`), same timeout, same worktree base commit.
- `--archived`, `--auto` (no permission prompts), fresh worktree per arm.
- The hidden test file is injected **after** the agent finishes — the agent never sees it.
- Tokens/latency come from `opencode` `step_finish` events (same as `harness/ab_test.py`).
- `tests_executed > 0` is fail-closed: a run with no tests is invalid.
- Sandboxes live in the system temp dir (outside the repo); the runner calls
  `opencode.real` directly, scrubs `HKIT_*`/`ORCA_*` env, and **sets `PWD` to the
  sandbox** — the agent's shell tool honours `$PWD`, not `getcwd()`, so without
  this it writes into the repo root.

## Run

```bash
# smoke (1 approach, fast)
uv run python harness/egd_probe/runner.py --approach baseline --reps 1

# full comparison
uv run python harness/egd_probe/runner.py --reps 3 --model cent-ai/hy4-flash-free
# report
uv run python harness/egd_probe/report.py
```

Outputs: `.storage/harness/egd_probe/results.json` and `report.md`.
