# Pesquisa de ferramentas de documentação e diagramas — 2026-12-19

Objetivo: achar ferramentas de documentação com muitas estrelas no GitHub, incluindo ferramentas com IA, testar as mais promissoras neste repositório e escolher o que usar para documentar o estado atual e o futuro do `agent-harness`.

Método:

- Busca com `gh search repos ... --sort stars` e leitura de estrelas com `gh api repos/<owner>/<repo>` em 2026-12-19.
- Testes reais em `/tmp/docs-tools` (fora do repositório) com um diagrama de exemplo e com este repositório.
- Nenhum resultado de teste foi adicionado ao Git; os achados estão aqui.

## 1. Resultado dos testes

| Ferramenta | GitHub | Estrelas | Tipo | Teste real | Resultado |
| --- | --- | ---: | --- | --- | --- |
| Mermaid + `mermaid-cli` | `mermaid-js/mermaid` | 91.588 | Diagrama em Markdown | `mmdc` 12.2.0 gerou SVG (200 KB) e PNG (12 KB) do diagrama de exemplo | Funciona. Renderiza nativo no GitHub. Melhor escolha para diagramas dentro das docs. |
| D2 | `terrastruct/d2` | 26.251 | Diagrama como código | binário v0.11.0 (macOS arm64) gerou SVG em 3,9 ms e PNG em 40 ms | Funciona. Melhor layout visual dos três testados. Não renderiza nativo no GitHub. |
| PlantUML | `plantuml/plantuml` | 13.484 | Diagrama UML como código | binário nativo 1.2026.10; `diamond` deu erro de sintaxe, depois gerou SVG/PNG | Funciona, mas a sintaxe é mais rígida. Bom para UML clássico. |
| MkDocs + Material | `mkdocs/mkdocs` e `squidfunk/mkdocs-material` | 22.611 + 27.687 | Site de docs a partir de Markdown | `uvx --from mkdocs-material mkdocs build --strict` levou 3,28 s; bloco Mermaid aceito com `superfences` | Funciona. Melhor opção rápida para gerar site local/CI. |
| Repomix | `yamadashy/repomix` | 30.013 | Empacota repo para contexto de IA | `npx -y repomix` 1.19.0; 217 arquivos, 632.418 tokens, 2,3 MB em 1,58 s; varredura de segredos | Funciona. Melhor ferramenta testada para dar contexto ao agente. |
| Gitingest | `cyclotruc/gitingest` | 16.380 | Extrai digest do repo para IA | `uvx gitingest .`; 159 arquivos, 553,1k tokens, 2,0 MB em 4,63 s | Funciona. Saída simples, árvore primeiro; mais lento e sem varredura de segredos no teste. |
| Graphify | `Graphify-Labs/graphify` | 162.625 | Grafo de conhecimento + skill de IA | `uvx --from graphifyy graphify extract . --code-only --no-cluster`; 516 arquivos de código, 7.198 nós, 18.712 arestas, 4,32 s; grafo de 7 MB | Funciona muito bem. Extração local por AST; `cycles`, `god-nodes`, `query` e `export callflow-html` funcionaram. |
| Understand Anything | `KnowifyLab/Understand-Anything` | 97.010 | Plugin de IA para grafo interativo | `npm` não tem pacote; instalação é por plugin (Claude Code/OpenCode/Codex) e precisa de modelo | Não testado de ponta a ponta. Promissor, mas exige instalar plugin e gastar tokens. |
| oh-my-mermaid | `oh-my-mermaid/oh-my-mermaid` | 3.510 | Skill de IA + CLI `omm` | `omm --help` funcionou; geração é pelo comando `/omm-scan` dentro do agente | CLI funciona; a geração depende de skill de agente. |
| DeepWiki Open | `AsyncFuncAI/deepwiki-open` | 18.626 | Wiki de repo com IA, self-hosted | Não testado; precisa Docker/helm e chaves de modelo | Candidato para wiki completo depois, se houver chave/ambiente. |
| Readme AI | `eli64s/readme-ai` | 3.017 | README com IA | Não testado; precisa de provedor de modelo | Candidato para atualizar README, mas não para diagramas. |
| Cartograph | `kiplening/cartograph` | 0 | Skill de IA com Mermaid | Não testado | Estrelas baixas; não entra na shortlist. |
| Doc-architect | `emilholmegaard/doc-architect` | 2 | Gera arquitetura de código | Não testado | Estrelas baixas; não entra na shortlist. |
| Repowise | `repowise-dev/repowise` | 8.640 | Índice para agentes de código | Não testado | Não é gerador de docs; útil como contexto de agente. |
| MarkItDown | `microsoft/markitdown` | 202.741 | Converte arquivos para Markdown | Não testado | Ferramenta de conversão, não de documentação de código. |
| Docling | `docling-project/docling` | 72.165 | Converte documentos para IA | Não testado | Ferramenta de parsing, não de docs de código. |
| Diagrams | `mingrammer/diagrams` | 42.861 | Diagrama de arquitetura cloud em Python | Não testado; precisa Graphviz (`dot` ausente) | Bom para arquitetura cloud; não é o melhor para documentar código. |
| Docusaurus | `facebook/docusaurus` | 66.954 | Site de docs em React | Não testado; stack Node pesada | Alternativa ao MkDocs, mas mais pesada para este repo. |
| mdBook | `rust-lang/mdBook` | 22.407 | Livro em Markdown em Rust | Não testado; binário ausente; Mermaid precisa de plugin | Alternativa leve; menos direta que MkDocs Material para Mermaid. |
| LikeC4 | `likec4/likec4` | 6.597 | Arquitetura como código (C4) | Não testado | Bom para modelo C4 vivo; não para docs gerais. |
| Structurizr | `structurizr/dsl` não achou; `structurizr/structurizr` | 621 | Modelo C4 | Não testado | Foco em C4; comunidade menor no GitHub. |

## 2. Gráficos e diagramas: comparação prática

Teste com o mesmo fluxo (`Intent/Spec -> Workshop Orchestrator -> Agent -> hkit -> Verify gate -> PASS/FAIL`):

- **Mermaid**: saída compacta (12 KB PNG), labels pequenos, mas o código vive em Markdown e renderiza direto no GitHub e no MkDocs Material. Melhor para docs versionadas.
- **D2**: saída mais bonita e legível (115 KB PNG), layout automático melhor, compilação em milissegundos. Melhor para diagramas de arquitetura “de apresentação”, mas exige render separado e não aparece nativo no GitHub.
- **PlantUML**: saída limpa e pequena (6,7 KB PNG), estilo mais clássico. Bom para UML, mas a sintaxe exigiu correção no teste e não é nativa no GitHub.

Decisão prática: usar **Mermaid** dentro das docs Markdown. Guardar D2 como opção para imagens finais de arquitetura quando o layout importar.

## 3. Ferramentas com IA: o que foi visto

- **Graphify** é a ferramenta com IA mais forte para este repo hoje. A extração de código é local (AST, sem chave de API); o resultado foi um grafo de 7.198 nós e 18.712 arestas em 4,32 s. Ele também gera HTML de call-flow com Mermaid. Pontos de atenção: 3 arquivos SQL ficaram pendentes por falta de `tree_sitter_sql`; os ciclos detectados incluem auto-imports e reexports de `lib.rs`, então a saída precisa de filtro antes de virar diagnóstico.
- **Understand Anything** é um plugin de agente com grafo interativo e pipeline multi-agente. Não foi testado de ponta a ponta porque precisa instalar plugin no agente e consome tokens. Vale testar depois com um worker dedicado.
- **oh-my-mermaid** é uma skill que gera `.omm/` com múltiplas perspectivas em Mermaid. O CLI `omm` existe e tem `validate`, `export` e `view`; falta o `/omm-scan` feito por um agente.
- **DeepWiki Open** gera wiki completo, mas precisa de Docker/helm e chaves de modelo. Fica para uma fase posterior.
- **Repomix** e **Gitingest** não geram docs sozinhos, mas preparam contexto para um agente gerar docs. Repomix foi mais rápido e ainda faz varredura de segredos.
- **Readme AI** pode atualizar o README, mas depende de provedor de modelo.

## 4. Recomendação para a documentação nossa

Base inicial:

1. **Markdown no repositório + Mermaid** para todos os diagramas. Renderiza no GitHub e serve de contexto para agentes.
2. **MkDocs Material** quando precisar de site local/CI com busca e navegação. Já foi testado com Mermaid via `pymdownx.superfences`.
3. **Repomix** com filtro de caminhos para dar contexto ao agente antes de gerar ou revisar docs.
4. **Graphify** como ferramenta auxiliar para grafo de dependências, ciclos e “god nodes”, sempre filtrando ruído.
5. **Validação por outro agente** (worker Orca) para checar links, afirmações, frontmatter e aderência ao código.

Não adotar agora: site React pesado (Docusaurus), ferramentas de arquitetura cloud (mingrammer), plugins de IA que exigem instalação global e chave sem necessidade (DeepWiki/Understand Anything) e geradores com poucas estrelas (Cartograph/doc-architect).

## 5. Onde a spec de docs entra

A SPEC-H65 já define o papel de documentação no ADLC:

- decisão e atualização de docs no mesmo PR;
- checagem de links, frontmatter, `INDEX.md` e staleness;
- docs-only como risco baixo;
- Tucupi como motor separado de conhecimento, consumido via CLI/MCP, sem virar segunda fonte de verdade.

Este relatório não muda a spec. Ele serve como evidência de ferramentas para a futura implementação do papel de docs e para o formato da nossa documentação. O rank com notas, rubricas para humanos e agentes, e o bom/ruim de cada ferramenta estão em [o scorecard](2026-12-19-docs-tools-scorecard.md).
