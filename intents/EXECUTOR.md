# Executor de SPECs

Como uma SPEC aprovada vira PR com evidência sem o owner acompanhar. O formato das peças
(INTENT, SPEC, DRAFT), os estados e a aprovação estão em [README.md](README.md).

## Antes de tudo: alinhamento (com o owner)

1. O owner manda um INTENT (no chat ou num arquivo). Claude grava em
   `intents/<data>-<slug>/INTENT.md` com `state: aligning`, nas palavras dele.
2. Claude quebra o INTENT em SPECs (milestones só agrupam) e escreve SPEC e DRAFT de cada
   uma, começando pela primeira que o owner pode aprovar.
3. Claude mostra ao owner, de forma curta, a SPEC, o DRAFT e as perguntas bloqueantes, e
   ajusta até ele dizer que está certo. Enquanto isso nada roda.
4. O owner aprova a SPEC. A sessão que ouviu grava o bloco `approval` (id da mensagem e as
   palavras dele, mais o `spec_hash`) e muda `state: approved`. Esse commit entra no
   `main` como qualquer mudança (PR e regra de merge do intent geral).
5. A sessão que gravou a aprovação pede ao canal uma rodada do executor na hora, para a SPEC
   começar sem esperar o próximo horário.

**Nada executa a partir de um INTENT sem SPEC aprovada pelo owner.**

## Uma rodada do executor

Uma rotina do canal dispara a rodada em horário fixo; o canal entrega a rodada a uma tarefa
com acesso ao GitHub, que segue os passos abaixo. A rodada repete para cada repo
(`agent-harness`, `llm-homelab`).

1. **Ler as regras.** Intent geral do repo (`docs/intent.md` no agent-harness,
   `docs/INTENT.md` no llm-homelab), `AGENTS.md`, este arquivo e o README. Com
   `pause: true`: não começa nada, não dispara o runner, não faz merge; só relata.
2. **Achar trabalho.** No `main`, as SPECs com `state: approved`, dependências `done` e sem
   PR aberto do branch `spec/<id>`. Ordem: `priority` do INTENT, depois da SPEC, depois a
   aprovação mais antiga.
3. **Conferir a aprovação.** `approval.evidence` existe; para `chat:<id>`, reler a mensagem
   pelo id e confirmar que o autor é o owner e que ela aprova esta SPEC; para `commit:<sha>`,
   o commit não tem trailer de Claude. O sha256 do texto da SPEC e do DRAFT abaixo do bloco
   do topo é igual ao `spec_hash` (comando no README). Falhou qualquer item: a SPEC volta para `aligned`, a rodada
   avisa o owner e não executa.
4. **Código na nuvem.** Branch `spec/<id>` a partir do `main`. O primeiro commit muda a SPEC
   para `state: running` e preenche `pr`. As tarefas do DRAFT viram commits; o PR traz o
   DRAFT como checklist e segue o template do repo. Gates `cloud` rodam no CI do PR.
5. **O que precisa do Mac vai para o runner** (seção abaixo), por `workflow_dispatch`, uma
   execução por vez. A rodada lê o resultado e anota no PR o run e os números.
6. **A/B e decisão.** Quando a SPEC pede medida: no mesmo branch, A e B diferem só nas
   flags `LLMH_*` (o `llmh bench` mede assim); para comparar o `main` com `spec/<id>`, são
   disparos intercalados, um por branch. Por padrão 3 repetições de cada lado, na mesma
   máquina, com o estado inicial registrado. A seção **Decisão** do PR traz a tabela A × B, a regra da SPEC, o
   veredito (promover, ficar atrás da flag, descartar) e os links dos runs. Sem regressão
   fora do limite da SPEC.
7. **Fechar.** Com todos os critérios de pronto batidos, o último commit muda a SPEC para
   `state: done` e marca os critérios. O PR passa pela revisão com a rubrica e pela regra
   de merge do intent geral. Ao entrar no `main`, a SPEC está feita e o resumo do milestone
   anda.
8. **Travou.** Pergunta que só o owner responde, gate que não passa depois de duas
   tentativas com causa diferente, ou algo que contradiz o intent geral: a SPEC vai para
   `state: blocked` com a pergunta na seção "Perguntas para o owner", o PR fica aberto, e a
   rodada avisa o owner. A rodada nunca afrouxa um gate, pula teste ou muda a SPEC para
   caber no resultado; mudar a SPEC pede nova aprovação.
9. **INTENT pronto.** Quando todas as SPECs estão `done` e os critérios do INTENT batem, a
   rodada abre um PR que muda o INTENT para `done` com a evidência, e pede a confirmação do
   owner.

## Runner do Mac

As regras do runner (fila, lock de GPU, estado da máquina, o que cada job roda e o que fica
público) moram num lugar só:
[`docs/ci-self-hosted-runner.md`](https://github.com/EduardoShibukawa/llm-homelab/blob/main/docs/ci-self-hosted-runner.md)
do llm-homelab, onde o runner está registrado. Para a rodada, o que importa:

- Os três workflows do Mac moram no llm-homelab e só são disparados manualmente ou pela API
  (`workflow_dispatch`): `engine (Mac GPU)`, `llmh bench (Mac GPU)` e
  `agent-harness (Mac)`. Um workflow novo só pode ser disparado depois de estar no `main`.
- A rodada só dispara com o `ref` de um branch `spec/<id>` de SPEC aprovada, nunca de outro
  branch.
- O resultado vem numa linha `AH_MAC_RESULT {json}` ou `LLMH_BENCH_SUMMARY {json}`, no log e
  nas annotations do job (`repos/<repo>/check-runs/<id>/annotations`), que a sessão na nuvem
  lê pela API. Ela não consegue baixar o zip do artefato.
- Disparo, por exemplo:
  `gh api -X POST repos/EduardoShibukawa/llm-homelab/actions/workflows/agent-harness-mac.yml/dispatches -f ref=main -f 'inputs[ref]=spec/ah-i001-s01' -f 'inputs[job]=verify' -f 'inputs[label]=ah-i001-s01'`;
  o run se acha pelo `label` no título.

## Dogfood: worker local pelo runner (AH-I001)

Uma fatia de SPEC pode ir para um worker com modelo local no Mac em vez de ser escrita na
nuvem:

1. A rodada monta o brief (`templates/worker_brief.md` do agent-harness): 1–2 arquivos, o
   objetivo, e um verificador com um assert por critério de aceite.
2. Dispara `agent-harness (Mac)` com `job=dogfood`, `llm=local` (o `serve` do llm-homelab),
   `goal` = o brief, `verify` = o verificador, `ref` = o branch da SPEC.
3. Lê o log do job pela API (`repos/.../actions/jobs/<id>/logs`): `AH_WORKER_RESULT {json}`
   (schema `worker_result/1`) e o patch em base64 entre `AH_PATCH_BEGIN` e `AH_PATCH_END`.
   Turnos, tempo e tokens vêm do `goal.json` e do git, nunca do que o modelo diz.
4. Confere o patch antes de aplicar: nada fora dos arquivos da fatia, nenhum teste removido
   ou pulado, nenhum verificador enfraquecido, nenhum aviso mascarado (`#[allow]`, skip). Se
   falhar, descarta e anota no PR.
5. Aplica o patch no branch da SPEC num commit próprio, com o `task_id` e o modelo na
   mensagem, e deixa o CI julgar. A tabela de medidas da rodada vai para o PR.

Sem LLM local no ar, o job falha em segundos (`llm-health`) e a fatia volta para a fila.

## O que a rodada nunca faz

- Aprovar SPEC, mudar `approval`, ou rodar SPEC que não está `approved`.
- Mexer em configurações do repo, secrets, branch protection ou no Mac (instalar, ligar ou
  desligar serviços). O que precisar disso vira pergunta ao owner.
- Pôr segredo, IP, hostname ou porta do homelab, ou o caminho da home do Mac, em arquivo,
  PR, comentário ou artefato.
- Merge fora da regra do intent geral, ou com `pause: true`.
