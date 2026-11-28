# EGD Probe — Example-Guided Development vs. Baselines

**Design Gate (2026-11-28)**

- **Target:** compare CONTROL vs the EGD umbrella practices (TDD/BDD/ATDD/SbE)
  plus a generic examples-first variant and a beyond-examples extension, on
  quality, active tokens and wall time.
- **Files:** this directory only (`<= 8` files); all writes under `.storage/harness/egd_probe/` and throwaway temp dirs (`tempfile.mkdtemp`). Nothing in Bronze/core/schemas/packs/bots.
- **Non-Goals:** no Rust core changes, no new network code (reuses `opencode run`), no commits, no edits to verifiers/judges.
- **Plan:** one domain task; each approach gets a different *process prompt*; same model/budget/seed; agent edits a fresh temp-dir sandbox; hidden pytest suite grades correctness; `opencode --format json` supplies tokens/latency.

## The article

[cucumber.io — Example-guided development](https://cucumber.io/blog/bdd/example-guided-development/)
(Matt Wynne, 2019). Core claim: TDD / BDD / ATDD / Specification-by-Example
are one practice seen from different angles — (1) express understanding as
executable examples, (2) write them before the code and let feedback guide it,
(3) involve domain experts. The post's most interesting passage is Nat Pryce's:
fuzz/property/metamorphic tests also "guide" development but aren't centered on
a single example — so Pryce's point is about what *guides* development, not a
claim that TDD is defined by examples. A natural abstraction is
*specification-first* (our interpretation, **not** a phrase Wynne or Pryce use):
examples, acceptance criteria and invariants are all specifications, and an
example is one instance.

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
feature-level automation. That is the tradeoff this probe measures: the ritual's
benefit vs. its overhead. The observed ~1.4x-1.9x token and ~1.5x-2.4x time
overhead is **domain-specific** (see Results), not a universal constant.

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
against `egd` (i.e. **TDD ⊂ EGD**, not TDD vs. EGD). The one caveat is Pryce's
point: a TDD practitioner can also be led by fuzz/property tests that are not
centred on a single example, so the umbrella is about *specifications that guide
code*, not about a mandatory example shape. The honest comparison is therefore
by *level*, not a flat race:

| level | arms | what it tests |
|-------|------|---------------|
| **CONTROL** | `baseline` | no examples-first ritual — implement the spec directly |
| **EGD umbrella — human rituals** | `tdd`, `bdd`, `atdd`, `sbe`, `egd` | the article's family: examples written first, feedback guides code; only the *ritual* differs |
| **EGD umbrella — agent-adapted** | `egd_agent` | same 3 big ideas, but ONE spec (examples+acceptance+invariants) then one implementation pass — no staged ceremony |
| **Beyond examples** | `property` | Pryce's extension: fuzz/metamorphic/property tests written first, not centred on specific examples |

The most important adaptation for an LLM: the four named practices are
**human-team coordination rituals** (Gherkin for stakeholders, face-to-face
acceptance negotiation, red-green-refactor one step at a time). For a single
agent those ceremony costs are pure overhead — in the discriminating `feature`
domain the family used ~1.4x-1.9x tokens and ~1.5x-2.4x time with no proven
quality gain (see Results). What survives is the 3 big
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
ATDD, SbE). All four now have an arm. Each domain runs **8 arms**
(`baseline`, `tdd`, `bdd`, `atdd`, `sbe`, `egd`, `egd_agent`, `property`).
`atdd` and `egd_agent` were added after the earlier simple/complex batches, so
those two frozen batches have 6 arms each; only the `feature` batch (24 runs)
has all 8.

Only the process prompt varies *within* a domain; spec, model, timeout and
hidden suite are identical across arms. (An earlier version leaked a
domain-specific `{hint}` cue into `tdd`/`egd_agent` and `{property}` only into
`property`; this was fixed so only the *process* text differs.) The simple domain is deliberately
trivial to expose the ceiling effect; the complex domain adds interacting
rules; the **feature** domain adds state, time and anchor drift so that
"exemplos pinam, suíte generaliza" can finally discriminate quality — the
worked examples pin a few cases while the hidden suite generalizes to unseen
combinations and stateful sequences under a fixed oracle. Run with
`--domain simple|complex|feature`; results land in `results.json` /
`results_complex.json` / `results_feature.json`.

Each approach receives the *same* domain spec and the *same* hidden-test grader.
Only the required process differs. This isolates the **process** as the variable.

## Results (what the data actually says)

Nos domínios `simple` e `complex` (n=3) todos atingiram `quality: 1.0` (efeito
teto) — sem poder de discriminar processos. No domínio `feature` (24 execuções,
8 braços), os números honestos são:

- `baseline` (controle): mediana `1.0`, 2/3 perfeitas, ~33.7k tokens, ~128s —
  o mais barato e rápido.
- Família EGD (`tdd`/`bdd`/`atdd`/`sbe`/`egd`): mediana `1.0` (8/15 perfeitas),
  mas ~58k tokens e ~267s — sobrecusto de ~1.4x-1.9x tokens e ~1.5x-2.4x tempo
  sem ganho de qualidade comprovado.
- `egd_agent`: **pior mediana (`0.9321`), 0/3 perfeitas e maior consumo
  (~65.5k tokens)** — eliminar a cerimônia não preservou a qualidade nem
  recuperou a eficiência neste domínio.
- `property`: mediana `0.9973`, 1/3 perfeita; a réplica 3 expirou (`agent_rc=124`,
  480s) e é contada como execução incompleta, não como aprovação perfeita.

Com n=3 e uma suíte ponderada por contagem bruta de testes (63,6% em
`next_date`), **não há poder estatístico para ranquear qualidade**. O `cost_usd`
é `0.0` em todas as execuções (o provedor não reporta custo); o custo comparável
é tokens ativos e tempo. A métrica mede **resultado e custo, não fidelidade ao
processo** — não há receipts de ordem de chamadas ou ciclos RED→GREEN (ver
limitação ZoomInfo acima). `report.py` mantém 4 casas decimais para que um
`0.9973` nunca vire `1.0` falsamente.

## Fairness controls

- Same model (`--model`), same timeout, same base commit.
- `--archived`, `--auto` (no permission prompts), a fresh temp-dir sandbox per arm (via `tempfile.mkdtemp`, not a git worktree).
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

# full comparison (simple; default timeout 240s)
uv run python harness/egd_probe/runner.py --reps 3 --model cent-ai/hy4-flash-free

# stateful feature domain needs a larger timeout (368 hidden tests)
uv run python harness/egd_probe/runner.py --domain feature --reps 3 --timeout 480 --model cent-ai/hy4-flash-free

# report (simple / complex / feature / all)
uv run python harness/egd_probe/report.py --domain feature
uv run python harness/egd_probe/report.py --domain all
```

Outputs: `.storage/harness/egd_probe/results.json` / `results_complex.json` /
`results_feature.json` and `report.md` / `report_complex.md` /
`report_feature.md`. `cent-ai/hy4-flash-free` is the validated model;
`cent-ai/deepseek-v4.1-flash-free` returned HTTP 404 `model_not_found` and is
unusable.
