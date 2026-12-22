---
type: Reference
id: REVIEW-RUBRIC
title: "Rubrica de revisão — auditoria do repositório e revisão de PR (versão 2)"
description: "Critérios com nota de 0 a 2 para a auditoria diária (arquitetura, código, testes, visão, docs, AI readiness) e para a revisão de cada PR (escopo, arquitetura, design, testes, anti-slop, docs, agentes), cada um com a referência em que se baseia. Define o formato do comentário no PR e do registro em docs/review/."
rag_index: false
tags: [review, rubric, audit, anti-slop, pr]
related:
  - CONVENTIONS.md
  - templates/validator_rubric.md
  - skills/review/SKILL.md
  - docs/best-practices/README.md
  - docs/apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
updated: 2026-12-22T00:00:00Z
---

# Rubrica de revisão — agent-harness (versão 2)

Uma rubrica para dois usos, com os mesmos IDs nos dois repositórios (`agent-harness` e
`llm-homelab`) para comparar rodadas:

- **Parte A — auditoria do repositório** (diária): as seis dimensões e os 30 critérios da
  versão 1, usada na auditoria de 2026-12-22 (`docs/reports/2026-12-22-repo-audit.md`, no PR #62).
  A versão 2 não muda os critérios; acrescenta a referência de cada um.
- **Parte B — revisão de PR**: o que um revisor olha num diff, com perguntas explícitas
  sobre o que dá para apagar, abstração sem uso e duplicação.

A rubrica **não substitui** os gates que já existem neste repo. Ela é a camada que vira
comentário legível no PR. A seção 6 diz o que veio de cada fonte local, o que é novo e o
que sugiro mudar.

## 1. Regras de pontuação

1. Cada critério recebe **0** (ausente ou violado), **1** (parcial) ou **2** (atende), ou
   **N/A** com o motivo numa linha.
2. Nota da dimensão = pontos ÷ (2 × critérios aplicáveis) × 10, arredondada para inteiro.
   Na Parte A, com os 5 critérios aplicáveis, é a soma (igual à versão 1).
3. **Toda nota cita o ID do critério e a evidência**: `arquivo:linha`, comando com
   resultado, ou link. Critério sem evidência conta 0 e fica marcado `sem evidência`,
   como a regra `UNKNOWN = 0` do [validator rubric](../../templates/validator_rubric.md).
   Motivo externo: juízes LLM têm viés de posição, de verbosidade e de favorecer texto
   parecido com o próprio ([Zheng et al., NeurIPS 2023](https://arxiv.org/abs/2306.05685));
   exigir evidência citável reduz a nota "por impressão".
4. **O revisor declara quem é.** O ideal é contexto limpo e outra família de modelo
   (validator rubric, [SPEC-H65 §2.4](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md)).
   Quando o revisor é da mesma família do autor, o comentário diz isso.
5. **Determinístico primeiro.** O que `fmt`, lint, CI ou `hkit verify` já cobrem não vira
   comentário de estilo; o revisor só cita o resultado do check
   ([SPEC-H65 §2.4](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md);
   [Google, What to look for in a code review](https://google.github.io/eng-practices/review/reviewer/looking-for.html), seção Style).
6. Notas valem para o SHA revisado. PR que muda depois da revisão volta a ser revisado.

## 2. Parte A — auditoria do repositório

Os critérios são os da versão 1. A coluna "2 quando" diz o que é atender; "Base" é a
referência. Onde não achei fonte externa sólida, a célula diz isso e o critério fica
como regra local.

### 2.1 Arquitetura

| ID | Critério | 2 quando | Base |
|---|---|---|---|
| A1 | Fronteiras documentadas | `ARCHITECTURE.md` e ADRs descrevem módulos, dependências e o que é proibido | [Nygard, Documenting Architecture Decisions (2011)](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions) |
| A2 | Código respeita as fronteiras | Núcleo puro e I/O na borda; fatias verticais (ADR-H09) | [Functional Core, Imperative Shell (Destroy All Software)](https://www.destroyallsoftware.com/screencasts/catalog/functional-core-imperative-shell); local: ADR-H09, `CONVENTIONS.md` B1 e B14 |
| A3 | Modularidade e acoplamento | Módulos profundos: interface pequena, implementação rica; sem pass-through | [Ousterhout, CS190 Modular Design](https://web.stanford.edu/%7Eouster/cgi-bin/cs190-winter18/lecture.php?topic=modularDesign) |
| A4 | Mapa bate com a árvore | Todo diretório e módulo citado existe, e o que existe está no mapa | [AGENTS.md](https://agents.md/) (agentes leem o mapa como verdade); local: `CONVENTIONS.md` B9 |
| A5 | Decisões registradas e reversíveis | ADR com status; decisão trocada fica `superseded` com link | [Nygard (2011)](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions) |

### 2.2 Código

| ID | Critério | 2 quando | Base |
|---|---|---|---|
| C1 | Format e lint limpos | `fmt --check` e lint sem aviso nas stacks do repo | [Rust Style Guide](https://doc.rust-lang.org/style-guide), [PEP 8](https://peps.python.org/pep-0008/); local: [`docs/best-practices/`](../best-practices/README.md) |
| C2 | Disciplina de erro e segurança | Erro propagado com contexto; sem `unwrap`/pânico fora de teste; sem exceção como controle de fluxo | [Rust Book, Recoverable Errors](https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html), [Rust API Guidelines (Dependability, Documentation)](https://rust-lang.github.io/api-guidelines/checklist.html), [Elixir design anti-patterns](https://elixir.hexdocs.pm/design-anti-patterns.html) |
| C3 | Orçamento de tamanho respeitado | Arquivos dentro do teto local (`<= 750` linhas formatadas) | Sem fonte externa para o número: é regra local (`AGENTS.md` invariante 4). Profundidade, não tamanho, é o critério de [Ousterhout](https://web.stanford.edu/%7Eouster/cgi-bin/cs190-winter18/lecture.php?topic=modularDesign) |
| C4 | Higiene | Sem código morto, órfão ou artefato versionado | [Google TotT, Eliminate YAGNI Smells (2017)](https://testing.googleblog.com/2017/08/code-health-eliminate-yagni-smells.html), [DORA, Code maintainability](https://dora.dev/devops-capabilities/technical/code-maintainability/) (mede código duplicado e sem uso) |
| C5 | Consistência | Mesmos padrões no repo todo | [PEP 8, "A Foolish Consistency"](https://peps.python.org/pep-0008/), [Rust Style Guide (motivação)](https://doc.rust-lang.org/style-guide) |

### 2.3 Testes

| ID | Critério | 2 quando | Base |
|---|---|---|---|
| T1 | Volume e cobertura de stacks | Cada stack com código tem suíte que roda | Sem fonte externa sólida para "volume"; a profundidade fica no T5 |
| T2 | Verde numa máquina limpa | Suíte passa num checkout novo com os comandos declarados | [DORA, Continuous integration](https://dora.dev/capabilities/continuous-integration/) (build automático e repetível), [pytest, Good Integration Practices](https://docs.pytest.org/goodpractices.html) |
| T3 | Determinismo e isolamento | Mesmo resultado em série e em paralelo; sem rede ou relógio real | [Google, Flaky Tests (Micco, 2016)](https://testing.googleblog.com/2016/05/flaky-tests-at-google-and-how-we.html) |
| T4 | Gates no CI e bloqueio de merge | CI roda em todo PR e o merge espera o verde | [DORA, Continuous integration](https://dora.dev/capabilities/continuous-integration/) (consertar o build quebrado antes de tudo) |
| T5 | Profundidade | Testes de comportamento público, negativos e de mutação | [Google TotT, Test Behavior Not Implementation (2013)](https://testing.googleblog.com/2013/08/testing-on-toilet-test-behavior-not.html), [Change-Detector Tests (2015)](https://testing.googleblog.com/2015/01/testing-on-toilet-change-detector-tests.html), [Petrović et al., mutation testing no Google](https://arxiv.org/abs/2103.07189v1) |

### 2.4 Visão

| ID | Critério | 2 quando | Base |
|---|---|---|---|
| V1 | Norte e métricas | O intent do owner ([`docs/intent.md`](../intent.md)) diz o objetivo e como medir, e os docs de visão batem com ele | [Scrum Guide 2020, Product Goal](https://scrumguides.org/docs/scrumguide/v2020/2020-Scrum-Guide-US.pdf); local: [`docs/intent.md`](../intent.md), a referência de visão desta rubrica |
| V2 | Marcos com critério de saída | Cada marco tem "pronto quando" verificável | [Scrum Guide 2020, Definition of Done](https://scrumguides.org/docs/scrumguide/v2020/2020-Scrum-Guide-US.pdf) |
| V3 | Fonte única sem contradição | O status de cada item mora num lugar só | Sem fonte externa sólida; o mais próximo é "confiabilidade" em [DORA, Documentation quality](https://dora.dev/capabilities/documentation-quality/). Regra local |
| V4 | Status honesto | O que diz "feito" tem evidência | Sem fonte externa sólida. Regra local (truthful spec audit, `CONVENTIONS.md` B12) |
| V5 | Foco e estabilidade | Pouca coisa em andamento ao mesmo tempo; marco fecha antes do próximo abrir | Fonte parcial: [DORA, Working in small batches](https://dora.dev/capabilities/working-in-small-batches/) |

### 2.5 Docs

| ID | Critério | 2 quando | Base |
|---|---|---|---|
| D1 | Índice e entrada | Uma porta de entrada que acha qualquer doc | [DORA, Documentation quality](https://dora.dev/capabilities/documentation-quality/) (findability) |
| D2 | Links e caminhos resolvem | 0 link relativo quebrado | Mesmo link acima (reliability); a checagem é mecânica |
| D3 | Docs batem com o código | Sem doc que descreve código que não existe mais | [DORA, Documentation quality](https://dora.dev/capabilities/documentation-quality/) ("actively created and maintained") |
| D4 | Onboarding humano | Uma pessoa nova sobe o projeto só com o README | [Diátaxis](https://diataxis.fr/) (tutorial e how-to) |
| D5 | Volume e navegação | Cada doc tem um tipo claro; nada duplicado | [Diátaxis](https://diataxis.fr/) (tutorial, how-to, referência, explicação); local: `CONVENTIONS.md` B10 |

### 2.6 AI quality/readiness

| ID | Critério | 2 quando | Base |
|---|---|---|---|
| R1 | Instruções de agente na raiz, curtas | `AGENTS.md` curto, com comandos, regras e mapa | [AGENTS.md](https://agents.md/), [Claude Code best practices ("Keep CLAUDE.md short")](https://code.claude.com/docs/en/best-practices) |
| R2 | Build e teste claros e rodáveis | Um comando de check que o agente roda sozinho e que dá pass/fail | [Claude Code best practices ("Give Claude a check to run")](https://code.claude.com/docs/en/best-practices), [SWE-agent (Yang et al.)](https://arxiv.org/abs/2405.15793v3) |
| R3 | Guardrails automáticos com feedback | Hooks e gates que bloqueiam e explicam; ação de risco exige humano | [Anthropic, Building effective agents (poka-yoke)](https://www.anthropic.com/research/building-effective-agents), [OWASP LLM06 Excessive Agency](https://genai.owasp.org/llmrisk/llm06:2025-excessive-agency/) |
| R4 | Skills, templates e specs para agentes | Contexto sob demanda, não tudo no prompt | [Anthropic, Effective context engineering (2025)](https://anthropic.com/engineering/effective-context-engineering-for-ai-agents) |
| R5 | Custo de contexto e veracidade | Docs que o agente lê são curtos e verdadeiros | [Effective context engineering](https://anthropic.com/engineering/effective-context-engineering-for-ai-agents) (context rot), [Liu et al., Lost in the Middle (TACL)](https://arxiv.org/abs/2307.03172v3) |

## 3. Parte B — revisão de PR

### 3.1 Classe de risco (antes das notas)

A classe vem do piso determinístico da
[SPEC-H65 §2.1](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md),
calculado por `hkit risk --diff --base <base> --json` (`crates/hkit-core/src/risk.rs`), e
define a profundidade da revisão. Vai sempre no comentário. Quem entra sem o owner é o
[`docs/intent.md`](../intent.md) que diz (seção Merge) e a SPEC-H65 §2.5: desde 2026-12-22,
PR aberto por Claude, revisado com esta rubrica e sem veredito "Bloqueado".

### 3.2 Critérios

| ID | Critério | 2 quando | Base |
|---|---|---|---|
| **Escopo** | | | |
| E1 | Uma mudança autocontida | O PR faz uma coisa; refatoração separada de feature | [Google, Small CLs](https://google.github.io/eng-practices/review/developer/small-cls.html) |
| E2 | Descrição bate com o diff | Before/after e "how" dizem o que o diff faz, nem mais nem menos | Mesma fonte; local: modelo de descrição do repo |
| E3 | Tamanho revisável | Cabe numa leitura; mudança mecânica grande vem em PR próprio | [Google, Small CLs](https://google.github.io/eng-practices/review/developer/small-cls.html) (~100 linhas ok, ~1000 grande demais) |
| E4 | Alinhado ao intent | O PR serve a uma prioridade do intent ([`docs/intent.md`](../intent.md)) ou diz por que não | Local: [`docs/intent.md`](../intent.md). Sem fonte externa: é a regra do owner |
| **Arquitetura** | | | |
| PA1 | Respeita as fronteiras locais | Nada viola ADR, `ARCHITECTURE.md` ou o núcleo Sans-IO | Base de A1–A2 |
| PA2 | Mudança de fronteira registrada | Nova dependência, crate, schema ou contrato vem com ADR ou spec | [Nygard (2011)](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions); local: validator rubric Gate 1 "ADR drift" |
| PA3 | Conflito com outros PRs abertos | Diz em que PRs encosta e em que ordem entram | [DORA, Continuous integration](https://dora.dev/capabilities/continuous-integration/) (integrar cedo, branches curtas) |
| **Design e padrões** | | | |
| PD1 | Módulo mais profundo, não mais raso | Sem wrapper que só repassa; interface menor que a implementação | [Ousterhout](https://web.stanford.edu/%7Eouster/cgi-bin/cs190-winter18/lecture.php?topic=modularDesign); local: `CONVENTIONS.md` A2 |
| PD2 | Decisão pura, efeito na borda | Lógica nova testável sem I/O | [Functional Core, Imperative Shell](https://www.destroyallsoftware.com/screencasts/catalog/functional-core-imperative-shell); local: B1 |
| PD3 | Erros explícitos | Sem fallback silencioso nem erro engolido | [Rust Book cap. 9](https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html), [Elixir anti-patterns](https://elixir.hexdocs.pm/what-anti-patterns.html); local: B5 |
| PD4 | Idioma da linguagem | Segue a página da stack em `docs/best-practices/` | [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html), [PEP 8](https://peps.python.org/pep-0008/), [Elixir anti-patterns](https://elixir.hexdocs.pm/what-anti-patterns.html) |
| **Testes** | | | |
| PT1 | Testa comportamento público | Nenhum teste espelha a implementação | [TotT 2013](https://testing.googleblog.com/2013/08/testing-on-toilet-test-behavior-not.html), [TotT 2015](https://testing.googleblog.com/2015/01/testing-on-toilet-change-detector-tests.html) |
| PT2 | Falharia se o código quebrasse | Inverter o ramo principal quebra um teste | [Google, What to look for](https://google.github.io/eng-practices/review/reviewer/looking-for.html) ("Will the tests actually fail when the code is broken?"), [Petrović et al.](https://arxiv.org/abs/2103.07189v1) |
| PT3 | Nada enfraquecido | Nenhum teste apagado, pulado ou com asserção afrouxada | Local: validator rubric Gate 0 "Anti Test Subversion" |
| PT4 | Evidência no SHA revisado | CI verde, ou o comando rodado com resultado, no SHA do comentário | [DORA, Continuous integration](https://dora.dev/capabilities/continuous-integration/); local: validator rubric Gate 2 |
| **Anti-slop e subtração** | | | |
| PS1 | Dá para apagar código ou doc? | O revisor procurou e não achou nada a apagar, ou o PR já apaga | [Fowler, Yagni](https://www.martinfowler.com/bliki/Yagni.html), [TotT, YAGNI Smells](https://testing.googleblog.com/2017/08/code-health-eliminate-yagni-smells.html); local: A6 "True Deletion" |
| PS2 | Abstração sem uso? | Nenhuma trait, interface ou helper com um só chamador | [TotT, YAGNI Smells](https://testing.googleblog.com/2017/08/code-health-eliminate-yagni-smells.html) (classe base com uma subclasse); local: A3 "Rule of Three" |
| PS3 | Duplica algo que existe? | Reusa o helper, schema ou doc canônico | [DORA, Code maintainability](https://dora.dev/devops-capabilities/technical/code-maintainability/); local: B8 |
| PS4 | Supressão ou mascaramento? | Nenhum `allow`, `ignore`, `skip`, `noqa` novo sem motivo aceito | Local: B3 e Gate 1 "Zero Clandestine Suppression" |
| PS5 | Prosa e comentário sem ruído | Comentário diz por quê; sem banner, narração ou "atualização" colada em doc velho | Local: B13; [Google, What to look for](https://google.github.io/eng-practices/review/reviewer/looking-for.html) (Comments) |
| **Segurança** | | | |
| SG1 | Sem segredo nem dado de infraestrutura | Nenhuma chave, token ou senha no diff, no histórico do branch ou no log dos jobs; nenhum IP (privado ou público), hostname ou porta de máquina real do homelab; `localhost` e `127.0.0.1` com porta não contam. Achado vale 0 e bloqueia, com a orientação de revogar o segredo primeiro | [OWASP, Secrets Management Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Secrets_Management_Cheat_Sheet.html) (§8.1 detectar antes do commit; §9.2 revogar o exposto), [GitHub, Removing sensitive data](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/removing-sensitive-data-from-a-repository) (revogar primeiro; clones e forks guardam a cópia), [CWE-200](https://cwe.mitre.org/data/definitions/200.html) (configuração de rede é informação sensível), [GitHub Actions, Secure use](https://docs.github.com/en/actions/reference/security/secure-use) (`::add-mask::` para valor sensível que não é secret); local: regra do owner no [intent](../intent.md) |
| **Docs** | | | |
| PDo1 | Docs que o PR torna falsos foram corrigidos | README, mapa, índice e specs batem com o diff | [DORA, Documentation quality](https://dora.dev/capabilities/documentation-quality/) |
| PDo2 | Doc novo tem lugar e tipo | Está no índice e tem um tipo (Diátaxis) | [Diátaxis](https://diataxis.fr/) |
| **Agentes** | | | |
| PAI1 | Instrução de agente curta e verdadeira | `AGENTS.md`, skills e briefs continuam curtos e certos | [AGENTS.md](https://agents.md/), [Claude Code best practices](https://code.claude.com/docs/en/best-practices) |
| PAI2 | Não amplia agência sem gate | Ferramenta, permissão ou ação automática nova tem gate e aprovação humana onde há risco | [OWASP LLM06](https://genai.owasp.org/llmrisk/llm06:2025-excessive-agency/), [OWASP LLM01](https://genai.owasp.org/llmrisk/llm01-prompt-injection/) |
| PAI3 | Afirmação com evidência | Todo "passa", "verificado" ou número cita comando ou recibo | Local: validator rubric Gate 1 "Receipt-cited claims" |

### 3.3 Perguntas obrigatórias de subtração

O comentário responde as quatro, mesmo quando a resposta é "não achei":

1. Que código, teste ou doc este PR permite apagar, e não apagou?
2. Há abstração, flag, parâmetro ou trait com um só uso?
3. Isto duplica algo que já existe no repo? Onde?
4. Que refatoração deixaria o módulo mais profundo, e ela cabe neste PR ou num próximo?

Motivo: agentes de código encontram poucas oportunidades de refatoração sem orientação
(15,6% com prompt genérico, 86,7% com o tipo de refatoração indicado) e parte das
refatorações sugeridas muda comportamento
([Liu et al., 2024](https://arxiv.org/html/2411.04444v1)). Em projetos que adotaram um
editor com IA, avisos de análise estática e complexidade subiram de forma persistente
([He et al., MSR 2026](https://arxiv.org/abs/2511.04427)). Perguntar sempre é a forma
barata de compensar.

### 3.4 Nota geral e veredito

- **Nota geral** = média das dimensões aplicáveis, com uma casa decimal.
- **Bloqueado**, qualquer que seja a nota: PT3 = 0; PS4 = 0; SG1 = 0 (segredo ou dado de
  infraestrutura no diff, no histórico ou no log); CI vermelho
  causado pelo PR.
- Repo sem CI: PT4 vale pelo comando que o revisor ou o autor rodou, citado.
- **Pronto para merge**: nota geral ≥ 8, nenhuma dimensão abaixo de 6, CI verde no SHA (ou
  vermelho só por falha que já existe na base, com o teste citado), e
  o intent permite o caminho de merge pedido.
- **Ajustar antes**: o resto.

Correção de refatoração feita por agente só entra com teste que prova o comportamento
igual (mesmo motivo de [Liu et al.](https://arxiv.org/html/2411.04444v1)).

## 4. Formato do comentário no PR

```markdown
## Revisão — rubrica v2 — <veredito>

SHA revisado `<sha>` · classe de risco `<classe>` · revisor `<quem; mesma família do autor?>`
Nota geral **<x.x>** · CI `<estado no SHA>`

| Dimensão | Nota | Motivo (critério e evidência) |
|---|---|---|
| Escopo | n | E1=2 …; E3=1 … `arquivo:linha` |
| … | | |

### O que dá para apagar ou simplificar
1. … (PS1–PS3, com caminho)

### Sugestões de refatoração e design
1. … (PD/PA, com motivo)

### Riscos e conflitos com outros PRs
- …

### Fixes e decisões
- Nesta revisão: nenhum. Quando houver: o fix, o porquê e o critério.

Registro: `docs/review/<data>-pr-<n>.md`
```

## 5. Registro em `docs/review/`

O mesmo texto do comentário vai para `docs/review/AAAA-MM-DD-pr-<n>.md`, com frontmatter
`pr`, `sha`, `rubric_version`, `nota_geral` e `veredito`. Uma nova rodada do mesmo PR vira
um arquivo novo com outra data, para o histórico ficar no git.

## 6. Alinhamento com o que já existe

### 6.1 O que veio do repo

| Fonte local | Como entra aqui |
|---|---|
| `CONVENTIONS.md` (10 regras A, 14 regras B) | Citadas pelo número em PA/PD/PS; não repetidas |
| `templates/validator_rubric.md` e `skills/review/SKILL.md` | Gates G0–G2 continuam o veredito de fatia de worker; PT3, PS4, PAI3 e a regra de evidência vêm deles |
| `docs/best-practices/*` | Fonte de PD4 e C1 para cada stack, já com links para os guias oficiais |
| SPEC-H65 §2.1 e §2.4, ADR-H11 | Classe de risco, independência do revisor e "sem ruído de estilo" |
| SPEC-H01 e `schemas/pr_scorecard.schema.json` | Scorecard determinístico (`mise run judge`); esta rubrica é a parte que um humano lê no PR |
| Auditoria de 2026-12-22 (rubrica v1, PR #62) | Parte A inteira, com os mesmos IDs |

### 6.2 O que é novo

- [`docs/intent.md`](../intent.md) como referência de visão (V1) e de alinhamento de PR (E4).
- A referência externa de cada critério (seções 2 e 3).
- A Parte B como lista única de critérios de PR, com as quatro perguntas de subtração.
- O formato do comentário e o registro em `docs/review/`.

### 6.3 O que sugiro mudar no que existe

1. **Merge automático (decidido em 2026-12-22).** O owner decidiu que PR aberto por Claude
   entra sozinho depois da revisão com esta rubrica (`docs/intent.md`, seção Merge; SPEC-H65
   §2.5). O [ADR-H13](../adr/ADR-H13-claude-opened-prs-merge-after-rubric-review.md)
   substitui essa parte do ADR-H11, como pede o validator rubric (Gate 1, "ADR drift"), e a
   SPEC-H64 §4.0 e o VISION_AND_MVP apontam para ele.
2. **A tabela da SPEC-H65 §2.1 listava só `docs/specs/**`**; o código já cobria também
   `docs/apps/*/specs/**` (`crates/hkit-core/src/risk.rs:54-55`). Corrigido neste PR.
3. **`skills/review/SKILL.md`** emite só o veredito JSON. Sugiro um passo final: publicar o
   comentário no formato da seção 4 quando a revisão é de PR.
4. **`docs/best-practices/elixir.md`** não liga para o guia oficial de anti-patterns do
   Elixir ([what-anti-patterns](https://elixir.hexdocs.pm/what-anti-patterns.html)), que
   cobre exatamente PD3/PD4.
5. **Branch protection.** O comentário no topo do `ci.yml` diz que o plano GitHub Free não
   tem branch protection, mas a API do GitHub mostrou em 2026-12-22 o `main` protegido, com
   os checks `Test`, `Workshop`, `Verify`, `Lint` e `Sandbox` obrigatórios e
   `enforcement_level: non_admins`. Como todo PR de Claude usa a conta do owner, que é
   admin, o merge com um check vermelho que também falha no `main` passa por cima da
   proteção. Sugiro corrigir o comentário do `ci.yml` e decidir se a proteção vale também
   para admins. É configuração do repositório, decisão do owner.

## 7. Domínio: agentes e juízes LLM

Critérios extras quando o PR mexe em agente, juiz, hook ou guardrail:

| ID | Critério | 2 quando | Base |
|---|---|---|---|
| X1 | Juiz LLM calibrado | Ordem trocada ou rubrica fixa contra viés de posição; confiança roteia para revisão forte | [Zheng et al.](https://arxiv.org/abs/2306.05685); local: SPEC-H01, SPEC-H65 §2.3 |
| X2 | Conteúdo externo tratado como dado | Texto de página, mail ou arquivo não vira instrução | [OWASP LLM01 Prompt Injection](https://genai.owasp.org/llmrisk/llm01-prompt-injection/) |
| X3 | Menor privilégio | Ferramenta nova pede só o escopo que usa | [OWASP LLM06](https://genai.owasp.org/llmrisk/llm06:2025-excessive-agency/) |
| X4 | Interface de ferramenta difícil de usar errado | Argumentos e descrições evitam o erro comum | [Building effective agents](https://www.anthropic.com/research/building-effective-agents), [SWE-agent](https://arxiv.org/abs/2405.15793v3) |

## 8. Fontes

Todas abertas em 2026-12-22. Artigos: [Zheng et al. 2023](https://arxiv.org/abs/2306.05685),
[Liu et al. 2023 (TACL)](https://arxiv.org/abs/2307.03172v3),
[Yang et al. 2024](https://arxiv.org/abs/2405.15793v3),
[Petrović et al. 2021](https://arxiv.org/abs/2103.07189v1),
[Liu et al. 2024](https://arxiv.org/html/2411.04444v1),
[He et al. 2026 (MSR)](https://arxiv.org/abs/2511.04427).
Guias: Google eng-practices, Google Testing Blog, DORA, Diátaxis, AGENTS.md, Rust (style
guide, API guidelines, Book), PEP 8, pytest, Elixir anti-patterns, Anthropic (context
engineering, building effective agents, Claude Code best practices), OWASP GenAI,
Scrum Guide 2020, Fowler (Yagni), Nygard (ADR), Ousterhout (CS190).
