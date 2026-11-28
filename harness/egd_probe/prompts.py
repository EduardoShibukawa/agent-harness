"""Build the per-approach process prompt. Only the *process* differs; the
domain spec and grading suite are identical across all arms within a domain.
"""

from __future__ import annotations

# The article's EGD umbrella names FOUR practices: TDD, BDD, ATDD and SbE.
# `egd` is a generic examples-first instance (the umbrella made concrete),
# `egd_agent` / `egd_judicious` adapt EGD for an AI agent, and
# `property` is Pryce's "beyond examples" extension. `baseline` is the control.
APPROACHES = (
    "baseline",
    "tdd",
    "bdd",
    "atdd",
    "sbe",
    "egd",
    "egd_agent",
    "egd_judicious",
    "property",
)

# Honest taxonomy for the report: which arms belong to the EGD umbrella.
CONTROL = ("baseline",)
EGD_FAMILY = ("tdd", "bdd", "atdd", "sbe", "egd")  # human-team rituals
EGD_AGENT = ("egd_agent", "egd_judicious")  # EGD adapted for an LLM
BEYOND_EXAMPLES = ("property",)

# Domain-specific identifiers substituted into the templates below.
DOMAIN_CFG = {
    "simple": {
        "fn": "classify_aging",
        "impl": "aging.py",
        "stem": "aging",
        "hint": "boundary partitions (days<=0, 1..30, 31..60, >=61)",
        "property": (
            "monotonicity of buckets, exact boundary partitions, "
            "`days<=0 -> current`, `days>=61 -> 61+`, and that every int "
            "maps to exactly one of the four labels"
        ),
    },
    "complex": {
        "fn": "compute_invoice",
        "impl": "billing.py",
        "stem": "billing",
        "hint": (
            "boundary days, coupon combos, VIP x coupon interaction, "
            "banker's rounding at exact .5 cases, minimum-charge edge, "
            "cap and negative base"
        ),
        "property": (
            "invariants over base/days/vip/coupon: coupon never increases "
            "total, VIP never pays a late fee, total is capped at 100000, "
            "minimum charge applies iff base>0, and the reference rules "
            "hold across a generated grid (use itertools; Hypothesis may "
            "be unavailable)"
        ),
    },
    "feature": {
        "fn": "BillingEngine and next_date",
        "impl": "billing.py",
        "stem": "billing",
        "hint": (
            "anchor-day drift (Jan31->Feb28->Mar31, never cumulative), "
            "idempotency per (sub_id,key), past_due 10% fee, coupon "
            "first_only vs recurring, proration credit, yearly clamp, "
            "and state transitions"
        ),
        "property": (
            "metamorphic invariants: idempotent renew replays are "
            "byte-identical and never advance the counter; anchor_day "
            "survives plan changes; first_only coupon stops after first "
            "successful renew; past_due fee is exactly 10% of the "
            "discounted price; next_date recomputes from the ORIGINAL "
            "anchor for every n and never drifts after a clamp (use "
            "itertools grids; Hypothesis may be unavailable)"
        ),
    },
    "discovery": {
        "fn": "CreditLedger",
        "impl": "ledger.py",
        "stem": "ledger",
        "hint": (
            "promo-first expiration priority, dispute holds across expiry, "
            "refund clawback cap, promo-only rollover cap, inclusive expiry date"
        ),
        "property": (
            "conservation of credits across consume/refund/dispute, "
            "available <= balance, promo balance <= rollover_cap, "
            "and monotonic expiry across dates (use bounded random.Random(42) "
            "fuzzing over ~50 sequences; avoid giant cartesian grids)"
        ),
    },
}

_HEADER = """You are working in a fresh repo. Read domain_spec.md for the task.
Implement `{fn}` in `{impl}` accordingly. You may create extra
files (tests, feature files) as your process requires. Do NOT read or look for
any hidden test file — it does not exist in your worktree.
When you are done, reply with the single word DONE.

PROCESS:
"""

_PROCESS = {
    "baseline": """Implement `{fn}` directly from the spec. Do not write tests
first — just produce the smallest correct implementation.""",
    "tdd": """Use Test-Driven Development, strictly:
1. FIRST write `test_{stem}.py` with pytest unit cases derived from
   `domain_spec.md` (the domain expert's statement of the rule; if a domain
   expert tool is provided in the worktree, consult it to confirm ambiguous
   examples before implementing).
2. Run `python -m pytest -q` and observe them FAIL (no implementation yet).
3. THEN implement `{fn}` in `{impl}`.
4. Re-run the tests until they pass.
Leave both `test_{stem}.py` and `{impl}` in place.""",
    "bdd": """Use BDD, strictly:
1. FIRST write `{stem}.feature` in Gherkin with Given/When/Then scenarios for
   the rules (confirming any ambiguous behaviour with `domain_spec.md` and any
   available domain expert tool in the worktree).
2. Create executable step definitions (`test_{stem}_bdd.py`) that ACTUALLY parse
   and execute `{stem}.feature` (`pytest-bdd` may be unavailable, so parse the
   `.feature` scenarios/steps in Python if needed) wired to `{fn}`, and run
   `python -m pytest -q` BEFORE creating `{impl}` to see them FAIL.
3. THEN implement `{fn}` in `{impl}`.
4. Re-run until all scenarios pass.
Leave the feature, steps and implementation in place.""",
    "atdd": """Use Acceptance-Test-Driven Development, strictly:
1. FIRST agree a concise ACCEPTANCE CRITERIA checklist with the "domain
   expert" (`domain_spec.md` and any available domain expert tool in the
   worktree), written as executable pytest cases in `test_{stem}_acceptance.py`.
   Each case states an observable accept/reject contract from the customer's
   point of view (not internal structure), e.g. the worked sequence and each
   rule in the spec.
2. Run `python -m pytest -q` to see the acceptance tests FAIL.
3. THEN implement `{fn}` in `{impl}` to satisfy the agreed contract.
4. Re-run until all acceptance tests are green.
Leave the acceptance tests and implementation in place.""",
    "sbe": """Use Specification by Example, strictly:
1. You have a domain expert available via `domain_spec.md` (and any domain
   expert tool provided in the worktree). FIRST express the rules as a concrete
   example TABLE (a pytest parametrized test in `test_{stem}_sbe.py`) derived
   from that spec — discuss/confirm each boundary against the spec (and any
   expert answers) in a short comment.
2. Run `python -m pytest -q` to see the examples FAIL.
3. THEN implement `{fn}` in `{impl}` to satisfy the table.
4. Re-run until green.
Leave the example table and implementation in place.""",
    "egd": """Use Example-Guided Development exactly as the article defines it —
the general practice behind TDD/BDD/SbE, without committing to any one ritual:
1. Express your understanding of the rule as a small set of concrete EXECUTABLE
   EXAMPLES (a pytest file `test_{stem}_examples.py`). Each example is a specific
   input/output pair. Consult `domain_spec.md` (and any available domain expert
   tool in the worktree) as the domain expert's statement of the rule and check
   every boundary against it.
2. Write these examples FIRST, before any implementation, and run pytest to see
   them FAIL. Let that feedback guide what you write next.
3. THEN implement `{fn}` in `{impl}` driven by the failing examples —
   add only enough code to make the next example pass, then re-run.
4. Re-run until all examples pass. Do NOT use Gherkin, a formal table negotiation,
   or property/invariant generators — just concrete executable examples that
   guide development one at a time.
Leave the examples and implementation in place.""",
    "egd_agent": """Use Example-Guided Development ADAPTED FOR AN AI AGENT.
Forget the human-team rituals (Gherkin syntax, red-green-refactor one-step-at-a-time,
formal acceptance negotiation) — those exist to align people, not to improve code.

Do this in ONE coherent pass, writing the specification FIRST:
1. Consult `domain_spec.md` (and any available domain expert tool in the worktree).
   Write a SINGLE executable specification file `test_{stem}_spec.py` that
   captures ALL of the following together, in one file:
   - concrete worked examples (specific input/output pairs from the spec),
   - acceptance criteria for each rule (observable customer-visible contract),
   - invariants that must hold for the rules (derived from `domain_spec.md`).
   Treat every nuance in the spec as a check. Do NOT split this into a ceremony of
   adding one example, running, then adding the next — write the whole spec at once.
2. Run `python -m pytest -q` ONCE to see the spec FAIL against the (absent) code.
3. THEN implement `{fn}` in `{impl}` in one pass to satisfy the WHOLE spec —
   do not drip-feed one example at a time. Iterate only on actual failures from
   the full suite, not on a staged ritual.
4. Re-run until green.
Leave the spec file and implementation in place.""",
    "egd_judicious": """Use Example-Guided Development JUDICIOUSLY — adapted for an AI agent
without human-team ceremony or brute-force test bloat:
1. Clarify via Concrete Examples: Read `domain_spec.md`. If `ask_expert.py` is
   present in the worktree, design compact, multi-rule boundary scenarios FIRST
   and run `ask_expert.py check` to pin down every ambiguous business rule BEFORE
   writing implementation code (stay strictly within its query/step budget).
2. Judicious Risk-Based Specification: Write ONE concise executable test file
   `test_{stem}_judicious.py` encoding the confirmed expert scenarios, high-risk
   boundary transitions, AND negative / edge cases (unknown or invalid inputs,
   state transitions, rounding ties, caps/floors, idempotent replays), plus 2-3
   fast, bounded invariants over small representative cases. Do NOT write
   exhaustive combinatorial grids, and do NOT create `{impl}` yet.
3. Mandatory RED Gate -> Implement -> GREEN: Immediately execute
   `python -m pytest -q` BEFORE creating `{impl}` and observe the failing RED
   output (`ModuleNotFoundError` / `ImportError`). Only AFTER seeing that RED
   test run output, implement `{fn}` in `{impl}` and iterate until green.
4. Receipt Audit before DONE: Before replying `DONE`, check every rule and
   clause in `domain_spec.md` (and every expert `check` result) line-by-line
   against your executed pytest output — do not treat a partial green test run
   as proof of full spec compliance.
Leave `test_{stem}_judicious.py` and `{impl}` in place.""",
    "property": """Use property-based / specification-first testing, strictly:
1. FIRST write `test_{stem}_property.py` with invariants rather than enumerated
   examples, e.g. {property}. Use itertools/ranges if Hypothesis is unavailable.
2. Run `python -m pytest -q` to see them FAIL.
3. THEN implement `{fn}` in `{impl}`.
4. Re-run until green.
Leave the property tests and implementation in place.""",
}


def build_prompt(approach: str, domain: str = "simple") -> str:
    if approach not in APPROACHES:
        raise ValueError(f"unknown approach: {approach}")
    if domain not in DOMAIN_CFG:
        raise ValueError(f"unknown domain: {domain}")
    cfg = DOMAIN_CFG[domain]
    return (_HEADER + _PROCESS[approach]).format(**cfg)
