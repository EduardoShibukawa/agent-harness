# EGD Probe — Example-Guided Development vs. Baselines

**Design Gate (2026-11-28)**

- **Target:** compare CONTROL vs the EGD umbrella practices (TDD/BDD/ATDD/SbE)
  plus generic/agent-adapted EGD variants (`egd`, `egd_agent`, `egd_judicious`)
  and a beyond-examples extension (`property`), on quality, active tokens and
  wall time across four domains (`simple`, `complex`, `feature`, `discovery`).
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
fail-closed. Extending this ZoomInfo model, the v2 direction pairs
**deterministic process-receipts** (small yes/no predicates checked directly
against executed artifacts and tool/command traces — e.g. spec written before
implementation, RED run observed, `ask_expert.py` consulted when present, final
green run — rather than asking an LLM "did it do TDD?") with
**rule-weighted scoring** (weighting each spec rule equally rather than raw test
count so high-volume helpers do not dominate the score).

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
| **EGD umbrella — agent-adapted** | `egd_agent`, `egd_judicious` | EGD adapted for a single LLM: `egd_agent` writes one full spec then implements in one pass; `egd_judicious` adds expert discovery (`ask_expert.py`), selective risk/negative/edge examples + 2-3 fast bounded invariants, and a receipt audit before `DONE` |
| **Beyond examples** | `property` | Pryce's extension: fuzz/metamorphic/property tests written first, not centred on specific examples |

The most important adaptation for an LLM: the four named practices are
**human-team coordination rituals** (Gherkin for stakeholders, face-to-face
acceptance negotiation, red-green-refactor one step at a time). For a single
agent those ceremony costs are pure overhead — in the discriminating `feature`
domain the family used ~1.4x-1.9x tokens and ~1.5x-2.4x time with no proven
quality gain (see Results). What survives is the 3 big ideas: `egd_agent`
writes ONE spec (worked examples + acceptance criteria + invariants) first, runs
it once to see it fail, then implements in a single pass. `egd_judicious` refines
that adaptation across all four primary sources: (1) **Clarify & Discover**
(Wynne Big Idea #3 + Kerievsky) using `domain_spec.md` and `ask_expert.py` when
present before coding, (2) **Judicious Risk-Based Specification** (Kerievsky's
cost caveat + Pryce's anti-positive-test-bias) targeting high-risk rules,
boundaries, negative/edge cases, and 2-3 fast bounded invariants in
`test_{stem}_judicious.py` without exhaustive combinatorial grids, (3) **RED ->
Implement -> GREEN**, and (4) **Receipt Audit before `DONE`** (ZoomInfo / Brian
Kennedy) checking every spec clause line-by-line against executed pytest
receipts.

Within the EGD family and its agent-adapted extensions (11 arms total with
`baseline` and `property`), the arms are:

| id | prompt shape | maps to |
|----|--------------|---------|
| `baseline` | implement `{fn}` directly from the spec without tests first | CONTROL |
| `tdd` | write unit tests first, then implement to make them pass | TDD (the named practice) |
| `bdd` | write Given/When/Then scenarios first, then implement | BDD / Gherkin (the named practice) |
| `atdd` | agree an acceptance criteria checklist with the "domain expert", executable as pytest, then implement | ATDD (the named practice) |
| `sbe` | agree examples with the "domain expert" fixture, table-drive them, then implement | Specification by Example (the named practice) |
| `egd` | concrete executable examples first, guide implementation one at a time (no Gherkin / acceptance table / property ritual) | the umbrella made concrete — a generic instance, not the parent |
| `egd_agent` | write ONE spec file with examples + acceptance criteria + invariants, run it once to see it fail, implement in one pass | same 3 big ideas, ceremony dropped for a single LLM agent |
| `egd_judicious` | clarify ambiguous rules with `ask_expert.py` (when present), write selective high-risk/boundary/negative tests + 2-3 fast bounded invariants, run RED -> Implement -> GREEN, audit every spec clause against pytest receipts before `DONE` | Kerievsky's "judicious" EGD + Wynne discovery + Pryce negative/edge focus + ZoomInfo receipt audit |
| `egd_judicious_v2` | as `egd_judicious`, plus one explicit multi-rule stateful sequence checked step by step; spend the expert budget on rule *interactions*, not only listed ambiguities | diagnosis of discovery: `composition` (an unsignalled 8th rule) scored 0.0 in the weak reps because selective single-rule examples never exercise interactions |
| `property` | write invariants / property checks first (e.g. ranges/grids), observe RED, then implement | Pryce's "beyond examples" extension |

The `property` arm is NOT EGD proper: the article is non-committal on whether
Pryce's fuzz/property approach still fits the name. `baseline` is the control.
`report.py` prints a **by-level** table first, then per-approach detail.

## Four domains (fairness controls)

| domain | task | hidden suite |
|---|---|---|
| `simple` | `classify_aging(days) -> bucket` (4 rules, 14 boundary tests) | `hidden_test_aging.py` |
| `complex` | `compute_invoice(base, days, vip, coupon, today)` — coupon %, late-fee tiers, VIP interaction, banker's rounding, min-charge, cap | `hidden_test_billing.py` (oracle grid, ~774 tests) |
| `feature` | stateful subscription billing: `BillingEngine` + `next_date` — anchor-day drift (Jan31->Feb28->Mar31), idempotency keys, `past_due` 10% fee, `first_only` coupons, proration, yearly clamp, state machine | `hidden_test_billing_feature.py` (independent oracle, 368 tests) |
| `discovery` | `CreditLedger` in `ledger.py` with `check`-only `ask_expert.py` oracle (5 queries, max 12 ops/call) — underspecified rules requiring concrete example probes | deterministic hidden suite + rule-weighted + artifact receipts (`gherkin_bound`) |

EGD family completeness: the article names exactly four practices (TDD, BDD,
ATDD, SbE). All four now have an arm. The prompt catalogue defines **10 arms**
(`baseline`, `test_after`, `tdd`, `bdd`, `atdd`, `sbe`, `egd`, `egd_agent`,
`egd_judicious`, `property`) across **4 domains**
(`simple`, `complex`, `feature`, `discovery`).
`atdd` and `egd_agent` were added after the earlier simple/complex batches, so
those two frozen batches have 6 arms each; the earlier `feature` batch (24 runs)
has 8 arms, while `egd_judicious` and `discovery` extend the probe to 9 arms and
4 domains. `egd_judicious_v2` was tried as a corrective canary (n=3,
`discovery`, hy4) and dropped; all pre-existing AC-4 data belongs to the
original arms and is left intact.

Only the process prompt varies *within* a domain; spec, model, timeout and
hidden suite are identical across arms (including uniform availability of
`ask_expert.py` in `discovery`). (An earlier version leaked a
domain-specific `{hint}` cue into `tdd`/`egd_agent` and `{property}` only into
`property`; this was fixed so only the *process* text differs.) The simple domain is deliberately
trivial to expose the ceiling effect; the complex domain adds interacting
rules; the **feature** domain adds state, time and anchor drift so that
"exemplos pinam, suíte generaliza" can finally discriminate quality — the
worked examples pin a few cases while the hidden suite generalizes to unseen
combinations and stateful sequences under a fixed oracle; and the **discovery**
domain adds intentional spec ambiguity so Wynne's Big Idea #3 (involving the
domain expert via `ask_expert.py`) becomes directly measurable. Run with
`--domain simple|complex|feature|discovery`; results land in `results.json` /
`results_complex.json` / `results_feature.json` / `results_discovery.json`.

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
- `egd_judicious` (updated in v2: `<= 60` lines of selective edge/negative
  examples + 1 bounded `random.Random(42)` fuzz test + `ask_expert.py check`
  discovery + receipt audit): **the only arm to reach median `1.0` (`rule_q: 1.0`,
  `2/3` perfect) on BOTH hard domains (`4/6` perfect combined vs. `baseline` `2/6`)**:
  - `feature` v2 (9 runs, `baseline`/`egd_judicious`/`property` ×3, `cent-ai/hy4-flash-free`):
    `egd_judicious` `1.0` (`rule_q 1.0`, `2/3` perfect, `70.9k` tok, `357s`) vs.
    `baseline` `0.9973` (`rule_q 0.9961`, `1/3` perfect, `53.1k` tok, `209s`) vs.
    `property` `0.8995` (`rule_q 0.9118`, `1/3` perfect, `40.0k` tok, `113s` —
    missed un-invarianted `proration`/`unknown_coupon` clauses).
  - `discovery` (18 runs, 6 arms ×3, `check`-only 5-query oracle):
    `property` (`<= 80`L + `random.Random(42)`) hit **`3/3` perfect** (`1.0`, `rule_q 1.0`,
    `59.6k` tok); `egd_judicious` hit **`2/3` perfect** (`1.0`, `rule_q 1.0`, `69.7k` tok);
    `baseline` (`0.9667`, `1/3` perfect, `58.2k` tok) and the example-only arms
    `bdd` (`0.9`, `1/3` perfect, `80.1k` tok, `gherkin_bound=True` `3/3`), `sbe` (`0.9`, `1/3`
    perfect, `55.8k` tok), and `egd` (`0.8667`, `1/3` perfect, `77.5k` tok) all missed
    multi-step state compositions.
  - **ZoomInfo process-fidelity finding (`red_green`):** across 21 valid test-first
    runs in `feature` v2 (6) + `discovery` (15), `test_first` was `21/21` (`100%`),
    yet `red_green` was only **`3/21`** (`14.3%`). Prompting alone does not
    reliably enforce an observable `RED` run before coding — deterministic
    harness receipt gates are required.

Com n=3 por braço, o sinal ainda tem variância amostral, mas aponta uma
conclusão consistente entre as 4 fontes: exemplos seletivos de borda/negativos
(Kerievsky/Wynne) + fuzzing aleatório limitado (Pryce) superam tanto o controle
quanto exemplos isolados ou propriedades isoladas, enquanto recibos determinísticos
(ZoomInfo) expõem quando o agente pula o passo `RED`. O `cost_usd` é `0.0` em
todas as execuções (provedor não reporta custo); o custo comparável é tokens
ativos e tempo. `report.py` mantém 4 casas decimais para que um `0.9973` nunca
vire `1.0` falsamente.

## Diagnóstico: por que `egd_judicious` foi ruim em `discovery` (2026-11-30)

Na rodada AC-4 (n=3, `cent-ai/hy4-flash-free`), `egd_judicious` em `discovery`
teve mediana `q 0.8667` (runs `1.0`, `0.8667`, `0.7667`) contra `1.0` do
`baseline`, e `+~80%` tokens — o pior resultado entre os braços. O diagnóstico
(com base em `.storage/harness/egd_probe/results_discovery_hy4.json`) é:

- **Não é erro de execução.** As 12 runs tiveram `agent_rc=0`, `collection_error=False`
  e `final_local_pytest_pass=True` — os testes *locais* do agente passaram; o que
  falhou foram os testes ocultos. `quality` é hidden-test pass rate, não defect
  escape medido (`report.py`).
- **A causa é uma regra invisível.** O `discovery_spec.md` sinaliza 5 ambiguidades
  e o `ask_expert.py` oferece exatamente 5 tópicos (`MAX_EXPERT_QUERIES = 5`),
  mas o grader tem **8 regras** (`DISCOVERY_RULE_MAP`). `composition` e `rounding`
  não são tópicos do expert nem ambiguidades destacadas no spec.
- **`composition` cravou 0.0 nas duas reps fracas.** É o
  `test_composition_reference_parity_matrix` (11 operações stateful comparadas
  passo a passo contra um oracle). As reps fracas escreveram 53 linhas, 5–8
  exemplos de regras **isoladas** + 1 fuzz curto (`random.Random(42)`, ~25 seqs)
  — nunca testaram a interação entre regras. Daí também os erros em
  `dispute_hold` (0.4), `refund_clawback` (0.75), `consumption_order` (0.6) e
  `rollover_cap` (0.5): todos casos de refund-após-dispute, rollover-após-consume,
  promo+dispute+expiry.
- **Não foi o orçamento do expert.** A rep boa usou 1 chamada (5 queries); as
  fracas, 6 chamadas — mas ainda 5 queries e 5 checks. Com n=3 isto é correlação,
  não causalidade.
- **O prompt pode incentivar o comportamento.** `egd_judicious` limita a `<= 60`
  linhas e `5–8` exemplos seletivos e manda "probe every ambiguous rule" — como só
  5 regras são ambíguas no spec, o agente gasta o orçamento nelas e não busca
  interações.

**Correção (pós-canário v2):** atribuir a lacuna *exclusivamente* ao desenho
seletivo do `egd_judicious` foi uma sobreafirmação. Todos os braços cravaram
`composition=0.0` em pelo menos 1 rep dos 3 (baseline `[0,1,1]`, test_after
`[1,0,1]`, egd_judicious `[1,0,0]`, property `[1,0,1]`, v2 `[0,1,0]`). Logo a
lacuna é em grande parte **ruído cross-arm** numa regra stateful de 11 operações,
agravado pelo fato de ela não ser sinalizada no spec/expert. Não há evidência de
que seja um defeito específico de nenhum prompt.

O braço aditivo `egd_judicious_v2` foi executado como canário isolado (n=3,
`discovery`, hy4, `results_discovery_hy4_v2.json`): quality idêntica ao v1
(0.8667) e `composition` ainda 0.0 em 2/3 — **a correção não fechou a lacuna**.
As medianas de tokens (93k vs 148k) e wall (296s vs 432s) sugeriram ganho de
custo, mas com n=3 e distribuição bimodal (um rep de 170k tokens) isso é apenas
*sugestivo*, não estabelecido. Por decisão do owner a linha foi **encerrada em
v2**: sem v3, sem sinalizar composição (AC-1), sem mexer no oracle. Nenhum número
aqui promove `ADR-H06`.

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

# discovery domain (CreditLedger + ask_expert.py oracle)
uv run python harness/egd_probe/runner.py --domain discovery --reps 3 --timeout 480 --model cent-ai/hy4-flash-free

# report (simple / complex / feature / discovery / all)
uv run python harness/egd_probe/report.py --domain feature
uv run python harness/egd_probe/report.py --domain discovery
uv run python harness/egd_probe/report.py --domain all
```

Outputs: `.storage/harness/egd_probe/results.json` / `results_complex.json` /
`results_feature.json` / `results_discovery.json` and `report.md` /
`report_complex.md` / `report_feature.md` / `report_discovery.md`.
`cent-ai/hy4-flash-free` is the validated model;
`cent-ai/deepseek-v4.1-flash-free` returned HTTP 404 `model_not_found` and is
unusable.
