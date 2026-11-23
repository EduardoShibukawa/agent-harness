# WS4: Agent Catalogs (Cent AI, dsh, DeepSeek)

> **Status (2026-11): catalogs implemented and tested; Orca registration NOT done.**
> Files live in `harness/agent-catalogs/` (not `extensions/`). Contract tests
> `harness/agent-catalogs/catalog.test.js` pass under both `bun test` and
> `node --test` (11/11). Registration in the agent-launch picker was not done:
> Orca has no CLI for registering catalogs (`orca plugin ...` manages plugins, not
> agent-launch catalogs), and the built-in catalogs live inside the signed app
> bundle (`/Applications/Orca.app/.../catalog-providers/`). Options: (a) copy the
> three catalogs into the app bundle (invasive, lost on Orca upgrade, may trip
> code-signature checks), or (b) wait for/request a user-level catalog directory
> or plugin-based catalog support in Orca. Decision needed from the owner.

## Objetivo
- Criar catálogos de modelos para Cent AI, dsh, DeepSeek
- Registro no Orca: adicionar ao agent-launch picker
- Model discovery via API/CLI

## Entregáveis
- [x] agent-session-option-catalog-centai.js
- [x] agent-session-option-catalog-dsh.js
- [x] agent-session-option-catalog-deepseek.js
- [ ] Registro no Orca agent-launch (não verificado)
- [ ] Testes: `orca agent list` mostra novos providers (não verificado)
- [x] Testes de contrato: `bun test harness/agent-catalogs/catalog.test.js` (11/11 pass)

## Contexto
- Catálogos existentes em: `/Applications/Orca.app/Contents/Resources/app.asar.unpacked/out/shared/agent-session/options/catalog-providers/`
- Agent-harness pode estender via extensões Pi ou plugin Orca
- Worktrees: harness-catalogs

---

## 1. Cent AI Catalog

### agent-session-option-catalog-centai.js
```javascript
// Catálogo Cent AI (Qwen Flash Free)
const { agentChoiceCliApply } = require('.../agent-choice-cli-apply');

exports.CENTAI_SESSION_OPTION_CATALOG = {
  supportsWorkerLaunchPreferences: true,
  models: [
    { 
      id: 'qwen3:8b-flash-free', 
      label: 'Qwen 3.8 Flash Free', 
      isDefault: true, 
      options: [] 
    },
    { 
      id: 'qwen3:14b-free', 
      label: 'Qwen 3.14B Free', 
      options: [] 
    },
    { 
      id: 'qwen3:32b-free', 
      label: 'Qwen 3.32B Free', 
      options: [] 
    },
  ],
  modelApply: agentChoiceCliApply('centai', [
    { kind: 'value', names: ['-m', '--model'], lift: 'separate-and-long-equals' }
  ], '--model'),
  unknownModelOptions: [],
  listModels: { 
    command: 'curl -s -H "Authorization: Bearer $CENTAI_API_KEY" https://api.cent.ai/v1/models',
    parse: (stdout) => {
      const data = JSON.parse(stdout);
      return data.data.map(m => ({ 
        id: m.id, 
        label: m.id, 
        options: [] 
      }));
    }
  }
};
```

### Localização
- Agent-harness: `harness/agent-catalogs/` (este repo)
- Ou via plugin Orca em `.pi/agent/extensions/`

---

## 2. dsh Catalog (DeepSeek Harness)

### agent-session-option-catalog-dsh.js
```javascript
// Catálogo dsh (DeepSeek Harness - CLI nativo Orca)
const { agentChoiceCliApply } = require('.../agent-choice-cli-apply');

exports.DSH_SESSION_OPTION_CATALOG = {
  supportsWorkerLaunchPreferences: true,
  models: [
    { 
      id: 'deepseek-chat', 
      label: 'DeepSeek Chat', 
      isDefault: true, 
      options: [] 
    },
    { 
      id: 'deepseek-coder', 
      label: 'DeepSeek Coder', 
      options: [] 
    },
  ],
  modelApply: agentChoiceCliApply('dsh', [
    { kind: 'value', names: ['-m', '--model'], lift: 'separate-and-long-equals' }
  ], '--model'),
  unknownModelOptions: [],
  listModels: { 
    command: 'dsh models --json 2>/dev/null || echo \'[{"id":"deepseek-chat"},{"id":"deepseek-coder"}]\'',
    parse: (stdout) => JSON.parse(stdout).map(m => ({ id: m.id, label: m.id, options: [] }))
  }
};
```

---

## 3. DeepSeek Catalog (via OMP / API direta)

### agent-session-option-catalog-deepseek.js
```javascript
// Catálogo DeepSeek API (via OMP ou provider nativo)
const { agentChoiceCliApply } = require('.../agent-choice-cli-apply');

exports.DEEPSEEK_SESSION_OPTION_CATALOG = {
  supportsWorkerLaunchPreferences: true,
  models: [
    { 
      id: 'deepseek-chat', 
      label: 'DeepSeek V3 Chat', 
      isDefault: true, 
      options: [] 
    },
    { 
      id: 'deepseek-coder', 
      label: 'DeepSeek Coder', 
      options: [] 
    },
    { 
      id: 'deepseek-reasoner', 
      label: 'DeepSeek R1 Reasoner', 
      options: [] 
    },
  ],
  modelApply: agentChoiceCliApply('omp', [
    { kind: 'value', names: ['-m', '--model'], lift: 'separate-and-long-equals' }
  ], '--model'),
  unknownModelOptions: [],
  listModels: { 
    command: 'omp models --json 2>/dev/null | jq \'.[] | select(.id | startswith("deepseek"))\'',
    parse: (stdout) => stdout.trim().split('\n').filter(Boolean).map(line => {
      const m = JSON.parse(line);
      return { id: m.id, label: m.id, options: [] };
    })
  }
};
```

---

## 4. Registro no Orca

### Via extensão Pi (agent-harness)
```typescript
// extensions/agent-catalogs.ts
import { CentAI_SESSION_OPTION_CATALOG } from './centai-catalog.js';
import { DSH_SESSION_OPTION_CATALOG } from './dsh-catalog.js';
import { DEEPSEEK_SESSION_OPTION_CATALOG } from './deepseek-catalog.js';

export function registerAgentCatalogs(pi: { on: (event: string, handler: any) => void }) {
  pi.on('agent.catalog.register', () => ({
    centai: CentAI_SESSION_OPTION_CATALOG,
    dsh: DSH_SESSION_OPTION_CATALOG,
    deepseek: DEEPSEEK_SESSION_OPTION_CATALOG,
  }));
}
```

### Via plugin Orca (worker-panel)
```json
// orca-plugin.json
{
  "id": "harness-agent-catalogs",
  "name": "Harness Agent Catalogs",
  "execution": "trusted-worker",
  "pluginApi": 1,
  "main": "src/worker.ts",
  "contributes": {
    "agentCatalogs": ["centai", "dsh", "deepseek"]
  }
}
```

---

## 5. Integração com hkit route

```rust
// crates/hkit-core/src/route.rs - discovered providers
pub fn discover_centai() -> Vec<DiscoveredModel> {
    // Chama API Cent AI /v1/models
    // Retorna models com cost_tier = 0 (free)
}

pub fn discover_deepseek() -> Vec<DiscoveredModel> {
    // Via OMP ou API direta
    // cost_tier baseado em pricing
}
```

---

## Testes
- [ ] `orca agent list` mostra centai, dsh, deepseek
- [ ] `orca agent launch --agent centai --model qwen3:8b-flash-free` funciona
- [ ] `hkit route --pool bulk-coder --free_only` retorna qwen3:8b-flash-free
- [ ] Model discovery via API/CLI funciona

## Critérios de Aceite
- [ ] 3 catálogos criados e registrados
- [ ] Workers lançam com `--agent centai|dsh|deepseek`
- [ ] Model picker funciona no Orca UI
- [ ] hkit route integra providers cloud free