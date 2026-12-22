# Intent do projeto — agent-harness

> **Este arquivo é do owner.** Toda rotina, tarefa e revisão lê este arquivo antes de agir
> e segue o que está aqui. Quando um spec, uma tarefa ou um pedido contradiz o intent, quem
> está agindo para e pergunta ao owner, em vez de escolher sozinho.
>
> O conteúdo abaixo é um **ponto de partida**, montado em 2026-12-22 a partir dos docs do
> repo, para o owner ajustar. Cada linha diz de onde veio.
>
> `hkit setup --apply --intent ...` reescreve este arquivo (`crates/hkit-cli/src/setup.rs`);
> não rode com `--intent` neste repo.

## Como usar

- O owner edita direto, num commit ou PR. A direção nova vale a partir do commit.
- Linhas curtas; o detalhe fica nos docs apontados.
- A rubrica de revisão ([`review/RUBRIC.md`](review/RUBRIC.md)) usa este arquivo como
  referência de visão (V1, V4) e de alinhamento de cada PR (E4).
- O owner revisa o trabalho enquanto ele anda e corrige o rumo aqui; quem está trabalhando
  relê este arquivo a cada rodada.

## Direção

- `hkit` é um piso de segurança determinístico e portátil. Cada projeto compõe o próprio
  harness em cima (regras, skills, hooks, verify, perfis), e o piso fica fixo. *(texto
  anterior deste arquivo)*
- Meta: uma fábrica de software que roda sem o owner acompanhar; entra um intent, sai uma
  mudança verificada. *([INTENT-V2](INTENT-V2.md) §1)*
- Todo trabalho é feito por agentes, com dogfood. Uma prática só fica se provar com medida.
  *(INTENT-V2 §1; "Judgment, not volume" no [VISION_AND_MVP](../VISION_AND_MVP.md))*
- Fluxo: INTENT → SPEC → TASKS → JUDGE → VERIFIER, com baseline desde o primeiro dia.
  *(INTENT-V2 §2)*
- O owner entra para alinhar e aprovar o intent, responder perguntas assíncronas, revisar
  plano e spec, e aprovar promoções. *(INTENT-V2 §2.2)*
- Perfil e tier de modelo deste repo: `middle`. *(texto anterior deste arquivo)*

## Prioridade agora

1. Validar o estado atual e medir o baseline (auditoria de 2026-12-22 feita).
   *(INTENT-V2 §7.1)*
2. Refatorar primeiro, por fatias verticais, com os padrões de cada stack.
   *(INTENT-V2 §7.2)*
3. Primeiro baseline: o dogfood do próprio `hkit` em outros repos. *(INTENT-V2 §7.3)*
4. Depois, os specs do V2 (H73–H78), em fatias. *(INTENT-V2 §7.4)*

## Não-objetivos e invariantes

- Projeto não muda o core; nenhuma invariante de segurança fica mais fraca; nada de
  preset congelado. *(texto anterior deste arquivo)*
- Bronze só leitura, nenhum segredo vaza, verificação falha fechada, `.storage/` fora do
  git. *([AGENTS.md](../AGENTS.md), INTENT-V2 §10)*
- Nada vai direto para o `main` sem PR. *(INTENT-V2 §10: "No push without owner approval")*

## Merge (decisão do owner, 2026-12-22)

- **PR aberto por Claude** (rotina ou tarefa) entra sozinho quando, no SHA atual: foi
  revisado com a [rubrica](review/RUBRIC.md), com o comentário no PR, e o veredito não é
  "Bloqueado"; não é rascunho; e nenhum check falha, a não ser um que também falhe no
  `main`. Vale para qualquer classe de risco.
- **PR aberto pelo owner** recebe só revisão e comentário; quem mergeia é ele.
- "Aberto por Claude" = commits com autoria ou coautoria de Claude e descrição com a marca
  do Claude Code (todo PR aparece com a conta do owner no GitHub).
- Substitui o "sem merge automático" anterior. Registrado também na
  [SPEC-H65 §2.5](apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md).

## Em aberto para o owner decidir aqui

1. **Docs que ainda dizem "sem merge automático".** O ADR-H11 (Accepted) diz que `high` e
   `critical` nunca entram sozinhos e pede kill switch e auditoria humana de 10% dos merges
   automáticos; a regra do repo pede um ADR novo com `Supersedes` para mudar isso. O
   VISION_AND_MVP e a SPEC-H64 também falam só do piloto `low`. Este arquivo e a SPEC-H65
   valem; os outros precisam ser alinhados.
2. **V1 antes do V2?** A auditoria de 2026-12-22 notou o V2 começando com o V1 aberto.
3. **O que mais você quer que toda rotina saiba antes de agir.**
