# Scorecard das ferramentas de documentação — 2026-12-19

Este scorecard complementa [a pesquisa de ferramentas](2026-12-19-docs-tools-research.md). A pergunta é: **qual conteúdo real cada ferramenta produziu, o que ele tem de bom e de ruim, e o que devemos levar para a nossa documentação?**

## 1. Régua de avaliação

Escala de 0 a 5 por critério. O total é a média ponderada, de 0 a 100.

| Critério | Peso | O que mede |
| --- | ---: | --- |
| Qualidade visual/legibilidade | 20 | O conteúdo gerado é fácil de ler e entender? |
| Fidelidade ao código/fonte | 20 | O conteúdo representa o repositório sem inventar? |
| Facilidade + velocidade | 15 | Instalar, rodar e repetir é simples e rápido? |
| Integração com Markdown/GitHub/CI | 15 | Vive no repo e renderiza sem servidor extra? |
| Determinismo/controle | 10 | A mesma entrada gera a mesma saída? Dá para filtrar? |
| Contexto para agente | 10 | Serve de contexto útil para um agente de IA? |
| Comunidade/manutenção | 10 | Estrelas e atividade do repositório |

Para ferramentas de **contexto para IA** (Repomix, Gitingest, Graphify) a régua muda: estrutura do conteúdo (25), filtros/cobertura (20), velocidade (15), segurança/redação (15), utilidade para agente (15), comunidade (10).

## 2. Rank de conteúdo visual e documentação

| Rank | Ferramenta | Visual | Fidelidade | Facilidade | Integração | Determinismo | Contexto agente | Comunidade | Score |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | MkDocs Material (site) | 5 | 4 | 4 | 5 | 5 | 3 | 5 | **89** |
| 2 | Mermaid (diagramas inline) | 4 | 4 | 4 | 5 | 5 | 4 | 5 | **87** |
| 3 | Graphify (callflow/grafo) | 4 | 4 | 4 | 3 | 4 | 5 | 5 | **81** |
| 4 | D2 (diagrama standalone) | 5 | 4 | 4 | 2 | 5 | 3 | 4 | **78** |
| 5 | PlantUML (UML) | 3 | 4 | 3 | 2 | 5 | 2 | 4 | **65** |

Leitura: MkDocs Material ganha como **apresentação**, não como gerador de conteúdo. Para conteúdo versionado no repo, Mermaid é o melhor equilíbrio. Graphify é o melhor para **extrair estrutura do código**. D2 tem o melhor visual, mas perde integração. PlantUML fica para UML clássico.

## 3. Rank de contexto para IA

| Rank | Ferramenta | Estrutura | Filtros | Velocidade | Segurança | Utilidade agente | Comunidade | Score |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | Repomix | 5 | 5 | 5 | 5 | 5 | 4 | **98** |
| 2 | Graphify (grafo + query) | 5 | 4 | 4 | 4 | 5 | 5 | **90** |
| 3 | Gitingest | 4 | 4 | 4 | 2 | 4 | 4 | **74** |

## 4. Conteúdo real gerado em cada teste

| Ferramenta | Conteúdo gerado | Evidência do teste | Veredito do conteúdo |
| --- | --- | --- | --- |
| Mermaid | 1 diagrama de exemplo + 4 diagramas do estado atual | SVGs de 193-214 KB; 4/4 renderizaram | Limpo, compacto, labels pequenos em diagramas largos |
| D2 | 1 diagrama de exemplo | SVG de 3,9 ms / PNG de 115 KB | Melhor layout e espaçamento; visual mais bonito |
| PlantUML | 1 diagrama de exemplo | SVG/PNG de ~6-7 KB após corrigir `diamond` | Funcional e clássico; sintaxe menos tolerante |
| MkDocs Material | Site HTML com página e Mermaid | `site/index.html`, build em 3,28 s | Bom para navegação; exige config de `superfences` |
| Repomix | Pacote do repo para IA | 217 arquivos, 632.418 tokens, 2,3 MB em 1,58 s; scan de segredos | Muito útil, mas precisa de filtro de caminhos |
| Gitingest | Digest do repo para IA | 159 arquivos, 553,1k tokens, 2,0 MB em 4,63 s | Simples; menos controle e sem scan observado |
| Graphify | Grafo de código + callflow HTML | 516 arquivos, 7.198 nós, 18.712 arestas em 4,32 s; `graph.json` de 7 MB; `callflow.html` de 29 KB com 3 seções, 2 diagramas Mermaid e 1 tabela de chamadas | Melhor extração de estrutura; ciclos têm ruído (auto-imports/reexports) e 3 SQL ficaram pendentes |
| oh-my-mermaid | Nenhum conteúdo gerado | Apenas `omm --help`; geração depende do `/omm-scan` | CLI existe, mas não foi possível comparar conteúdo |
| Understand Anything | Nenhum conteúdo gerado | Não testado (plugin + modelo) | Sem evidência de conteúdo nesta rodada |
| DeepWiki Open | Nenhum | Não testado (Docker + chaves) | Sem evidência nesta rodada |
| Readme AI | Nenhum | Não testado (provedor de modelo) | Sem evidência nesta rodada |

## 5. Bom e ruim de cada ferramenta

| Ferramenta | Bom | Ruim | Levar para a nossa? |
| --- | --- | --- | --- |
| Mermaid | Nativo no GitHub; Markdown puro; determinístico; 4/4 diagramas renderizaram | Layout limitado; labels pequenos; diagramas muito grandes ficam densos | **Sim, como padrão** |
| D2 | Melhor visual; compila em milissegundos; tema e layout fortes | Não renderiza no GitHub; precisa de passo de build | Opcional para imagens de apresentação |
| PlantUML | UML completo; saída pequena; roda offline | Sintaxe rígida; visual datado; não é nativo no GitHub | Não como padrão |
| MkDocs Material | Site rápido; busca; navegação; Mermaid via extensão; build em 3,28 s | Aviso de compatibilidade MkDocs 2/Zensical; precisa de config | Sim, quando precisar de site local/CI |
| Repomix | Rápido; filtros; scan de segredos; formato pronto para LLM | Pacote completo fica grande (632k tokens neste repo); precisa de recorte | **Sim, para contexto de agente** |
| Gitingest | Simples; árvore do repo primeiro; bom para leitura rápida | Mais lento; menos controle; sem scan de segredos no teste | Fallback simples |
| Graphify | Extração AST local; grafo consultável; `cycles`, `god-nodes`, `query`, callflow; sem chave de API no modo código | Ciclos com ruído; falta `tree_sitter_sql` para 3 arquivos; saída não é doc pronta | **Sim, como ferramenta auxiliar** |
| oh-my-mermaid | Perspectivas aninhadas por módulo; `validate`/`export`/`view`; formato `.omm/` | Geração exige skill de agente; conteúdo não foi gerado aqui | Inspiração para docs por módulo |
| Understand Anything | Grafo interativo e visão de domínio; pipeline multi-agente | Plugin + tokens; não testado; risco de custo alto | Testar depois com worker dedicado |
| DeepWiki Open | Wiki completo self-hosted; Q&A | Docker/helm + chaves; mais infraestrutura | Avaliar em fase futura |
| Readme AI | Pode atualizar README rapidamente | Só README; depende de modelo | Baixa prioridade |

## 6. Lições para a nossa documentação

1. **Separar conteúdo, diagrama e apresentação.** Mermaid escreve o diagrama no Markdown; MkDocs só apresenta; Graphify extrai estrutura; o agente escreve e valida o texto.
2. **Nunca depender só do agente de IA.** A base deve ser determinística (AST, grep, receipts do `hkit`) e o agente só explica e valida o que existe no código.
3. **Gerar contexto com filtro e proteção.** Repomix mostrou que o pacote completo é grande demais e que a varredura de segredos é obrigatória antes de mandar código para um modelo.
4. **Validar com outro agente.** A validação da `w11` pegou links, frontmatter, INDEX e estrelas; esse passo deve virar parte do papel de docs (SPEC-H65) e do `hkit verify`.
5. **Documentar por módulo, não só um arquivo gigante.** O formato `.omm/` (perspectivas por módulo) é uma boa inspiração para manter contexto incremental.
6. **Aceitar ruído com filtro.** Graphify gerou 20 ciclos, muitos por auto-import/reexport. Uma ferramenta nossa precisa de regra explícita para ignorar ruído conhecido.
 7. **Manter o padrão atual:** Markdown + Mermaid + links no `docs/INDEX.md` + validação no `hkit verify` + relatório de pesquisa com data. É simples, versionado e serve de contexto para qualquer agente.

## 7. Rank por rubricas qualitativas

O scorecard acima mede propriedades observáveis (renderizou, tempo, tamanho, campos). Uma doc boa também precisa ser boa para **humanos** e para **agentes**. Esta seção usa julgamento qualitativo, com evidência do teste, em vez de uma métrica determinística.

### Rubrica H — Humano

Pergunta: uma pessoa entende o sistema e age com segurança?

| Critério | Peso | O que observar |
| --- | ---: | --- |
| Clareza | 20 | Linguagem direta, sem jargão sem explicação, ideia principal primeiro |
| Estrutura | 20 | Seções, mapa, sumário, ordem de leitura |
| Diagramas | 20 | O diagrama explica o fluxo e não vira um emaranhado |
| Acionabilidade | 15 | Diz o que fazer, o que evitar e onde clicar/rodar |
| Confiança/fontes | 15 | Aponta arquivos, comandos e evidências; não inventa |
| Navegação | 10 | Links, índice, busca, próximo passo |

| Ferramenta | Clareza | Estrutura | Diagramas | Acionável | Confiança | Navegação | Score H |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| MkDocs Material | 5 | 5 | 4 | 3 | 4 | 5 | **87** |
| Mermaid | 4 | 4 | 5 | 3 | 4 | 4 | **80** |
| Graphify (callflow) | 4 | 5 | 4 | 4 | 4 | 3 | **80** |
| D2 | 5 | 4 | 5 | 2 | 4 | 2 | **73** |
| PlantUML | 4 | 4 | 4 | 2 | 4 | 2 | **67** |
| Repomix | 2 | 4 | 1 | 3 | 5 | 2 | **57** |
| Gitingest | 3 | 4 | 1 | 3 | 4 | 2 | **57** |

Leitura humana: MkDocs ganha como experiência de leitura; Mermaid e Graphify empatam em conteúdo útil; Repomix e Gitingest não são docs para humanos, são insumo.

### Rubrica A — Agente

Pergunta: um agente acha o fato certo, com fonte, sem gastar contexto demais?

| Critério | Peso | O que observar |
| --- | ---: | --- |
| Fontes/rastreabilidade | 20 | Aponta arquivo, linha, símbolo ou comando |
| Estrutura | 20 | Seções e IDs estáveis; fácil fatiar |
| Densidade de sinal | 20 | Pouco texto, muito fato útil; sem repetição |
| Estabilidade de links/IDs | 15 | Caminhos e âncoras não quebram com facilidade |
| Tamanho/contexto | 15 | Cabe no orçamento do agente ou tem consulta filtrada |
| Verificabilidade | 10 | Dá para conferir contra o repo e rodar um check |

| Ferramenta | Fontes | Estrutura | Sinal | Estável | Contexto | Verificável | Score A |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Graphify (grafo + query) | 5 | 5 | 5 | 4 | 5 | 5 | **97** |
| Repomix | 4 | 5 | 5 | 5 | 2 | 4 | **83** |
| Mermaid | 4 | 4 | 3 | 5 | 4 | 4 | **80** |
| MkDocs Material | 4 | 5 | 3 | 4 | 3 | 4 | **77** |
| D2 | 4 | 4 | 3 | 4 | 3 | 4 | **73** |
| PlantUML | 4 | 4 | 3 | 4 | 3 | 4 | **73** |
| Gitingest | 3 | 4 | 4 | 4 | 2 | 3 | **67** |

Leitura para agentes: Graphify é o melhor contexto porque dá nó/arquivo/linha e consulta com orçamento de tokens. Repomix é forte para contexto bruto, mas o pacote completo é grande. Mermaid serve bem porque o código do diagrama fica no repo.

### Três visões, uma decisão

- **Determinístico:** MkDocs 89, Mermaid 87, Graphify 81.
- **Humano (H):** MkDocs 87, Mermaid 80, Graphify 80.
- **Agente (A):** Graphify 97, Repomix 83, Mermaid 80.

A combinação que atende às três visões sem criar um sistema novo é: **Markdown + Mermaid para conteúdo**, **Graphify como extrator auxiliar**, **Repomix com filtro para contexto de agente** e **MkDocs Material só quando precisar de site**. As rubricas H e A ficam como checklist para avaliar a documentação que criarmos e para a futura implementação do papel de docs (SPEC-H65).
