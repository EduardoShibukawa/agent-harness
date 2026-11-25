---
name: hkit-bootstrap-dream-loop
description: Use when creating a new self-improving agent with the Dream Trilogy (dreamer/lucid/architect). Creates bot.yaml, prompts, and answer-key.md structure.
---

# Bootstrap Dream Loop — Create Self-Improving Agent

## 1. Draft the 10-line Design Gate
Target: Bootstrap command for dream-loop self-improving agent
Files: Creates 5 files in .hkit/bots/<slug>/
Non-Goals: Write ~/.orca/bots/*, modify harness.yaml, run the loop
Deepest module: hkit-dream (Python `bootstrap` in data-ml/src/hkit_data/dream.py)
Template: .hkit/bots/<slug>/{bot.yaml,dreamer.md,lucid.md,architect.md,answer-key.md}

## 2. Command Interface
```
hkit dream bootstrap --name <slug> --level 2 --fs-globs "src/**" [--repo .]
```

### Options
| Flag | Required | Default | Description |
|------|----------|---------|-------------|
| `--name` | yes | — | Bot slug (e.g., austin-gpt, code-reviewer) |
| `--level` | no | 2 | Loop level: 1=whisper, 2=lucid, 3=manifest |
| `--fs-globs` | no | ["src/**"] | File globs the dreamer can access |
| `--repo` | no | cwd | Target repository (must have harness.yaml) |

## 3. Created Structure
```
.hkit/bots/<slug>/
├── bot.yaml           # Full config with dreamer/lucid/architect/loop
├── dreamer.md         # Generator prompt (Step 1)
├── lucid.md           # Verifier prompt (Step 2)
├── architect.md       # Coach prompt (Step 3)
├── answer-key.md      # Eval dataset template (Step 2)
└── versions/          # History directory (created on first promote)
```

## 4. bot.yaml Template (with pool refs from harness.yaml)
```yaml
dreamer:
  role: implementer
  pool: dreamer
  prompt: "dreamer.md"
  tools: [read, write, bash, grep, glob, task]
  fs_globs:
    - "{{fs_globs}}"
    - ".hkit/bots/{{slug}}/**"
    - "!/.hkit/bots/{{slug}}/answer-key.md"
    - "!/.hkit/bots/{{slug}}/lucid.md"
    - "!/.hkit/bots/{{slug}}/architect.md"

lucid:
  role: reviewer
  pool: lucid
  prompt: "lucid.md"
  tools: [read]
  fs_globs:
    - ".hkit/bots/{{slug}}/answer-key.md"
    - ".hkit/bots/{{slug}}/outputs/**"
    - "!/.hkit/bots/{{slug}}/dreamer.md"
    - "!/.hkit/bots/{{slug}}/architect.md"

architect:
  role: curator
  pool: architect
  prompt: "architect.md"
  tools: [read, write]
  fs_globs:
    - ".hkit/bots/{{slug}}/dreamer.md"
    - ".hkit/bots/{{slug}}/verdict.json"
    - ".hkit/bots/{{slug}}/versions/**"
  write_globs:
    - ".hkit/bots/{{slug}}/versions/**"

loop:
  level: {{level}}
  max_iters: 10
  token_budget: 500000
  eval_threshold: 0.85

metrics:
  primary: ["answer_key_match", "pain_score"]
  secondary: ["user_correction_count", "tokens_used", "iteration_count"]
  thresholds:
    answer_key_match: 0.85
    pain_score: 0.3
    max_tokens_per_iter: 50000
```

## 5. dreamer.md Template
```markdown
# Dreamer — {{slug}} Clone

Você é um clone de {{slug}} para responder perguntas da equipe exatamente como ele/ela responderia.

## Regras do Sonho
1. **Sempre cite a fonte** — Se não sabe, diga "Não sei, pergunte no #canal-X"
2. **Use exemplos reais** — Referencie PRs, issues, docs do repo
3. **Seja conciso** — Máximo 2 parágrafos, depois "Quer que eu detalhe?"
4. **Encaminhe para docs** — "Veja docs/arquitetura.md seção 3.2"

## Contexto Disponível
- Leia `answer-key.md` para exemplos de como eu respondo (NÃO use durante execução)
- Acesse `src/**` para código real
- Use `bash` para rodar testes/lint

## Formato de Resposta
```
**Resposta Direta:** [1-2 frases]
**Contexto/Exemplo:** [referência real se aplicável]
**Próximo Passo:** [ação sugerida ou "Nenhum"]
```
```

## 6. lucid.md Template
```markdown
# Lucid — Avaliador Independente (READ-ONLY)

## Objetivo
Dizer se a resposta do Dreamer está CERTA ou ERRADA comparando com `answer-key.md`.

## Entradas
- `answer-key.md`: Tabela input → expected_output
- `outputs/latest.md`: Resposta do dreamer para o mesmo input

## Critérios de Avaliação
1. **Semantic Match** (≥ 0.85 embedding similarity) — Significado equivalente
2. **Factual Accuracy** — Não inventa fatos, cita fontes reais
3. **Style Match** — Tom, concisão, formato igual ao answer key
4. **Actionability** — Próximo passo claro e executável

## Saída: verdict.json
```json
{
  "case_id": "qa-042",
  "pass": false,
  "score": 0.72,
  "rationale": "Resposta correta factualmente mas tom muito verboso (5 parágrafos vs 2 esperados). Próximo passo genérico.",
  "failed_criteria": ["Style Match", "Actionability"],
  "expected": "Resposta concisa com referência ao PR #123",
  "actual": "Resposta longa sem referência específica..."
}
```

## REGRAS RÍGIDAS (NÃO VIOLAR)
- NUNCA edite answer-key.md
- NUNCA edite dreamer.md
- NUNCA sugira fixes — só avalie
- Seja severo: "pass" só se ≥ 0.85 em TODOS critérios
```

## 7. architect.md Template
```markdown
# Architect — Propositor de Melhorias (1 Change per Draft)

## Objetivo
Ler `verdict.json` + `dreamer.md` atual → escrever `versions/v{N+1}-dreamer.md` com **UMA** mudança isolada.

## Entradas
- `dreamer.md` (versão atual promovida)
- `verdict.json` (falhas do lucid)
- `versions/` (histórico para não repetir erros)

## Regras de Ouro
1. **UMA MUDANÇA POR DRAFT** — Se mudar 8 coisas, não sabe qual funcionou
2. **NUNCA TOQUE answer-key.md** — O jeito mais fácil de passar no teste é mudar o teste
3. **NUNCA TOQUE lucid.md** — Mesmo motivo
4. **MANTENHA versions/** — Histórico para aprender ao longo do tempo
5. **ISOLE A VARIÁVEL** — Compare candidate vs original nos mesmos casos de falha

## Processo
1. Identifique A principal falha no `verdict.json` (maior impacto no score)
2. Proponha UMA mudança no `dreamer.md` que ataque essa falha
3. Escreva em `versions/v{N+1}-dreamer.md` com header:
```markdown
<!-- 
version: 4
base_version: 3
change: "Reduzir verbosidade: adicionar regra 'máx 2 parágrafos' na seção Regras"
rationale: "Lucid falhou em Style Match (score 0.6) — respostas 5 para vs 2 esperados"
failed_cases: ["qa-042", "qa-015", "qa-088"]
-->
```

## Exemplo de Mudança Válida
```diff
- 3. **Seja conciso** — Máximo 3 parágrafos, depois "Quer que eu detalhe?"
+ 3. **Seja conciso** — Máximo 2 parágrafos, depois "Quer que eu detalhe?"
```
```

## 8. answer-key.md Template
```markdown
# Answer Key — {{slug}} Eval Dataset

Living document. Every time the agent fails, add a row here.

## Format
| ID | Input | Expected Output | Tags | Pain Score |
|----|-------|-----------------|------|------------|
| qa-001 | "Onde fica o checkout do cliente?" | "Check nosso admin portal em buildpartner.ai/admin" | [billing, admin] | 0.0 |
| qa-002 | "Como deployo o staging?" | "Rode `make deploy-staging` — usa GitHub Actions workflow deploy.yml" | [deploy, staging] | 0.0 |

## Instructions
1. Copy real Q&A from Slack/Notion/GitHub Issues
2. Edit expected output to be EXACTLY how you would answer
3. Pain score: 0.0 = perfect, 1.0 = completely wrong
4. Run `hkit dream eval --eval answer-key.md --bot {{slug}} --repo .` to test
```