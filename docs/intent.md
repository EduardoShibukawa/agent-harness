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
- Sem merge ou push automático. *(texto anterior deste arquivo; INTENT-V2 §10 diz "No push
  without owner approval")*

## Em aberto para o owner decidir aqui

1. **Merge automático.** A linha acima proíbe; o VISION_AND_MVP permite um piloto só para
   risco `low`, depois do W2 e com aprovação; a SPEC-H65 proíbe para `critical` e `high`. A
   rotina de revisar, corrigir e mergear combinada em 2026-12-22 precisa de uma linha aqui
   dizendo o que pode entrar sozinho.
2. **V1 antes do V2?** A auditoria de 2026-12-22 notou o V2 começando com o V1 aberto.
3. **O que mais você quer que toda rotina saiba antes de agir.**
