# Gauntlet — Visão Final: O Super Team

## Tese

O Gauntlet é um **Super Team de agentes**: não um único agente maior, e não um enxame caótico, mas um time pequeno, especializado e disciplinado. Cada agente tem papel, contexto, limites e critérios de sucesso. O time trabalha em loop curto, passa por gates de evidência e só entrega quando consegue provar que a mudança está pronta — ou explicar claramente por que não está.

## O Super Team

Na visão final, o Gauntlet opera como um time de elite com papéis complementares:

| Papel | Missão | Não faz |
|---|---|---|
| **Coach / Orchestrator** | Entende a tarefa, escolhe o padrão de orquestração, define escopo, orçamento e critério de saída. | Não implementa no escuro; não ignora limites de custo. |
| **Planner / Council** | Propõe abordagens, explicita tradeoffs, sintetiza um plano executável. | Não vira debate infinito; não substitui verificação. |
| **Builder** | Implementa a mudança no escopo definido, com handoff claro. | Não amplia escopo silenciosamente; não marca pronto sem evidência. |
| **Verifier** | Roda checks determinísticos: testes, lint, typecheck, build, políticas. | Não aprova por "parece bom"; não substitui julgamento humano em risco alto. |
| **Reviewers** | Avaliam por lentes distintas: correção, segurança, simplicidade, edge cases, UX/contrato quando aplicável. | Não duplicam o mesmo checklist genérico; não bloqueiam sem evidência. |
| **Judge / Composer** | Consolida sinais, resolve conflitos, decide: aprovar, corrigir, escalar ou parar. | Não faz auto-merge; não esconde incerteza. |
| **Human Owner** | Define objetivo, aceita risco, aprova mudanças sensíveis e calibra o sistema. | Não precisa microgerenciar cada passo rotineiro. |

## Como o Super Team trabalha

```text
Tarefa
  -> Coach define padrão e budget
  -> Planner/Council propõe (quando necessário)
  -> Builder implementa
  -> Verifier executa checks determinísticos
  -> Reviewers avaliam em paralelo (quando útil)
  -> Judge decide: PASS | FIX | ESCALATE | STOP
  -> Fix loop com feedback estruturado
  -> Entrega auditável
```

O padrão não é fixo. O Super Team escolhe a formação certa:

- **Tarefa simples:** 1 agente + checks.
- **Mudança média:** builder + verifier + 1 rodada de fix.
- **Tarefa ambígua:** council leve antes de implementar.
- **Tarefa crítica/sem oráculo claro:** reviewers especializados + judge.
- **Tarefa grande e separável:** lanes paralelas com ownership claro.
- **Tarefa com teste automático forte:** best-of-N.

## Visão final

Na visão final, o Gauntlet é a camada que permite a qualquer dev/empresa operar com um Super Team de IA:

1. **Confiável:** toda decisão importante tem evidência, artefato e motivo de parada.
2. **Adaptativo:** escolhe o padrão de orquestração pelo tipo de tarefa, risco e orçamento.
3. **Econômico:** usa mais agentes só quando o ganho esperado supera o coordination tax.
4. **Auditável:** cada run produz trilha de execução, diffs, checks, reviews e decisão final.
5. **Seguro:** limites de comando, sandbox/worktree, redaction, aprovação humana para ações sensíveis.
6. **Aprendente:** aprende com runs passados quais formações funcionam por classe de problema, sem auto-promover mudanças perigosas.

## O que o sucesso parece

Um usuário entrega uma tarefa difícil e o Gauntlet:

- escolhe a formação certa do time;
- paraleliza só o que é independente;
- usa testes/checks como fonte primária de verdade;
- usa reviewers/judges onde o julgamento importa;
- converge em poucas rodadas;
- entrega um relatório claro: o que mudou, o que foi verificado, o que falta, quanto custou.

## Princípios inegociáveis

- **Evidência antes de opinião.**
- **Contexto fresco por papel.**
- **Coordenação barata.**
- **Parada explícita.**
- **Humano no comando quando o risco pede.**
- **Sem auto-merge.**
