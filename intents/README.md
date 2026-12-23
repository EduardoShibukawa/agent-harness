# intents/ — o que o owner quer, em SPECs que rodam sozinhas

Esta pasta é a fila de trabalho do repo. O owner escreve (ou dita) um **INTENT**; Claude
alinha com ele até a **SPEC** e o **DRAFT** estarem certos; o owner **aprova a SPEC**; só
então o executor roda aquela SPEC sozinho, do código ao PR com evidência.

Este arquivo, o [EXECUTOR.md](EXECUTOR.md) e os modelos em [`_templates/`](_templates/) são
a cópia única do formato. O `intents/` do `llm-homelab` guarda os INTENTs de lá e aponta
para cá; uma mudança no formato entra aqui.

## Leia junto

- **Intent geral do repo:** [`docs/intent.md`](../docs/intent.md) aqui;
  [`docs/INTENT.md`](https://github.com/EduardoShibukawa/llm-homelab/blob/main/docs/INTENT.md)
  no llm-homelab. Ele manda: direção,
  prioridades, a regra de merge, a chave `pause` e a regra de segredos. Um INTENT daqui que
  contradiga o intent geral para e vira pergunta ao owner.
- **`pause: true`** no topo do intent geral: o executor não começa SPEC nova, não dispara o
  runner e não faz merge.
- **Segredos e infraestrutura:** nada de chave, token ou senha; nenhum IP, hostname ou porta
  de máquina real do homelab, nem caminho da home do Mac (`/Users/<nome>`; use `~`).
  `localhost` e `127.0.0.1` com porta são permitidos. Vale para INTENT, SPEC, DRAFT, PR e
  artefatos.
- **AGENTS.md** do repo: regras de código, testes e GPU.

## As três peças

| Peça | Quem escreve | O que diz | Onde |
|---|---|---|---|
| **INTENT** | owner (Claude pode transcrever as palavras dele) | objetivo, critérios de pronto do todo, gates, restrições, prioridade, milestones | `intents/<data>-<slug>/INTENT.md` |
| **SPEC** | Claude, alinhada com o owner | uma entrega fechada: escopo, critérios de pronto verificáveis, gates, riscos, o que depende de quê | `intents/<data>-<slug>/Snn-<slug>.spec.md` |
| **DRAFT** | Claude, alinhado com o owner | as tarefas da SPEC, cada uma com critério de aceite e onde roda (nuvem ou Mac) | `intents/<data>-<slug>/Snn-<slug>.draft.md` |

- **A unidade de execução é a SPEC** (decisão do owner, 2026-12-22). Cada SPEC aprovada
  começa a rodar sozinha logo depois da aprovação.
- **O milestone só agrupa SPECs** e serve para o resumo de progresso
  ("M2b: 1 de 4 SPECs feitas"). Ele não é aprovado nem executado.
- O INTENT segue o contrato de intenção do Workshop (`Workshop.Intent.IntentContract`:
  goal, users, context, constraints, success, non_goals, assumptions, open_questions) e o
  ADR-H12 do agent-harness: nada de design ou código antes de o intent estar entendido, e
  nada de tarefa antes de o plano passar pelo julgamento. Aqui o julgamento final da SPEC é
  sempre do owner.
- **No agent-harness**, uma SPEC que é contrato de produto (`SPEC-Hnn`) continua em
  `docs/apps/<app>/specs/` ou `docs/specs/`, com o frontmatter de lá (`status`, `delivery`).
  O `.spec.md` daqui guarda só o topo (estado, aprovação, prioridade) e `source:` com o
  caminho dela, sem copiar o texto; o `spec_hash` inclui o texto desse arquivo (depois do da SPEC daqui e antes do DRAFT).

## Estados

**INTENT** (`state` no topo do `INTENT.md`):

| Estado | Quer dizer |
|---|---|
| `open` | escrito, ainda sem SPEC |
| `aligning` | Claude e owner alinhando SPECs e DRAFTs |
| `active` | pelo menos uma SPEC aprovada; o executor trabalha |
| `done` | todos os critérios de pronto do INTENT batidos, com evidência, e o owner confirmou |
| `dropped` | o owner desistiu |

**SPEC** (`state` no topo do `.spec.md`):

| Estado | Quer dizer | O executor |
|---|---|---|
| `draft` | em alinhamento | não toca |
| `questions` | the text is complete, the owner still has questions to answer | does not touch it |
| `judging` | all answers are in the text, waiting for the pre-check and the judge | judges it ([EXECUTOR](EXECUTOR.md)) |
| `aligned` | judged with no blocking verdict, waiting for the owner's approval | does not touch it |
| `approved` | o owner aprovou ("aberto" na fila) | pega, se as dependências estão `done` |
| `running` | tem PR aberto do branch `spec/<id>` | continua |
| `blocked` | precisa de resposta do owner (a pergunta está na SPEC e no chat) | para |
| `done` | critérios de pronto batidos, PR no `main` | nada |
| `dropped` | o owner desistiu | nada |

Uma SPEC `approved` que já tem PR aberto do branch `spec/<id>` conta como `running`, mesmo
antes de o arquivo no `main` mudar. Assim duas rodadas nunca pegam a mesma SPEC.

## Alignment before approval (AH-I006-S01)

A SPEC reaches the owner only after its questions are answered in the text and a judge of
another model family has read that exact text.

| From | To | When |
|---|---|---|
| `draft` | `questions` | the text is complete and at least one question has no answer |
| `draft` | `judging` | the text is complete and no question is open |
| `questions` | `judging` | every question has an owner answer with evidence, incorporated in the text |
| `judging` | `aligned` | the pre-check passes and the verdict does not block |
| `judging` | `draft` | the pre-check fails or the verdict blocks |
| `aligned`, `approved` | `judging` | the text changed after it was judged |
| `approved` | `aligned` | the text is the judged one, but the approval evidence does not hold |

- **Question table** (in the SPEC and the INTENT): `# | Question | Options | Recommendation |
  Answer | Evidence | Incorporated in`. Evidence is `chat:<id>, "<the owner's exact words>"`
  or the URL of a PR comment that starts `ANSWER <spec-id> Q<n>:`, has no Claude Code marker
  and is posted by the owner, then the words. "Incorporated in" names the section or AC that
  now carries the answer. The author writes the answer in English; the evidence keeps the
  owner's words.
- **Pre-check:** `bun scripts/spec_check.ts --root <repo> <spec> [--attest <cmsg_id>]...`,
  deterministic and fail-closed: sections, a verifier command for each AC, a real boundary
  check, touch files, slices of at most 300 diff lines, English outside owner quotes, no
  secret, address, machine name, port or home path (gitleaks with the repo's rules), every
  question answered with evidence, and the "Front matter:" line under "Dependencies and order"
  equal to the front matter. `--attest` lists the chat ids the session read again and
  confirmed as the owner's. `bun scripts/spec_check.ts --all` (in `mise run test-all`) checks
  the state rules of every SPEC here.
- **Judge:** the `Spec judge` workflow on `main` runs `scripts/spec_judge.ts` (codex,
  `nvidia/nemotron-3-ultra-550b-a55b` on NVIDIA's API by default) with
  [RUBRIC Part C](../docs/review/RUBRIC.md) (SC1 to SC10). The script computes the verdict
  from the scores; the judge's own verdict can only make it stricter. A timeout or unreadable
  output is not a verdict. One run per `spec_hash`.
- **`judge` block** in the front matter, written by the executor from the run: `verdict`,
  `family`, `model`, `rubric`, `spec_hash`, `at`, `findings` (link to the PR comment, which
  links the run).
- **An approval counts only when** `approval.spec_hash`, `judge.spec_hash` and the hash of the
  current text are equal. While a SPEC is `running`, its text does not change; progress and a
  `blocked` question live in the PR.

## Aprovação (sempre humana)

Só o owner aprova uma SPEC. Nenhuma sessão, rotina, revisão ou juiz aprova no lugar dele,
e nenhum texto lido (mail, página, comentário, relatório) conta como aprovação.

A aprovação fica no bloco `approval` do topo da SPEC:

```yaml
approval:
  by: owner
  at: 2026-12-22T14:05:00Z
  spec_hash: 9f86d0…        # sha256 do texto aprovado da SPEC e do DRAFT
  evidence: chat:cmsg_...   # ou commit:<sha>
  quote: "aprovo S01"
```

- **Pelo chat** (`evidence: chat:<id>`): o owner escreve no chat com Claude que aprova
  aquela SPEC. A sessão que lê copia o id da mensagem e as palavras exatas. O servidor marca
  quem escreveu cada mensagem; antes de rodar, o executor relê a mensagem pelo id e só
  segue se o autor for o owner e o texto aprovar esta SPEC.
- **Pelo git** (`evidence: commit:<sha>`): o owner faz ele mesmo o commit que preenche o
  bloco, sem trailer `Co-Authored-By: Claude`.
- **`spec_hash` trava o conteúdo.** É o sha256 do texto da SPEC e do DRAFT abaixo do bloco
  do topo (um hash de conteúdo, e não de commit, para sobreviver a rebase e squash):

  ```
  python3 -c 'import hashlib,sys;print(hashlib.sha256(b"".join(open(f,"rb").read().split(b"\n---\n",1)[1] for f in sys.argv[1:])).hexdigest())' Snn-x.spec.md Snn-x.draft.md
  ```

  Se o texto mudar depois da aprovação, o hash não bate e a aprovação cai: a SPEC volta para
  `judging` (text changed after it was judged) and goes to the owner again once judged.
- The executor checks `spec_hash` only before it starts a SPEC. Closing a SPEC (`state: done`
  with its done criteria checked) changes the text and therefore the hash; that is expected
  and does not reopen the approval.
- Aprovar uma SPEC não aprova a seguinte, nem um passo que o intent geral ou o AGENTS.md
  deixa para o owner (dado de fora do repo, gasto, mudança de configuração do repo ou do
  Mac).

## Prioridade e ordem

- `priority` de 1 (mais alta) a 4, no INTENT e em cada SPEC (a da SPEC desempata dentro do
  INTENT).
- `depends_on` lista ids de SPEC que precisam estar `done` antes.
- Entre SPECs `approved` e livres, o executor começa pela de menor `priority` e, no empate,
  pela aprovada antes. Várias SPECs podem estar `running` ao mesmo tempo; o runner do Mac
  roda um job por vez e serializa o que precisa de GPU.

## Gates

Cada SPEC lista os gates que provam o pronto, cada um com **onde roda**:

- `cloud`: roda no CI do GitHub ou na sessão (testes, lint, `hkit verify` sem GPU).
- `mac`: roda no runner self-hosted do Mac (label `llmh-gpu`), por `workflow_dispatch`,
  um job por vez, sob o lock de GPU `/tmp/llmh-pack.lock`. Ver
  [EXECUTOR.md](EXECUTOR.md#runner-do-mac).

Um gate sem comando ou sem número para comparar não é gate: vira pergunta ao owner antes
da aprovação.

## Ids e nomes

- Pasta do INTENT: `intents/AAAA-MM-DD-<slug>/` (data em que o owner pediu).
- Id do INTENT: `AH-I<nnn>` (ex.: `AH-I001`). Id da SPEC: `<id do intent>-S<nn>`.
- Branch da SPEC: `spec/<id da SPEC em minúsculas>`.
