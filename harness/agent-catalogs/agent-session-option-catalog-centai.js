"use strict";
/**
 * Cent AI (Qwen Flash Free family) session option catalog.
 *
 * Registration target: Orca's `getAgentSessionOptionLaunchCatalog` /
 * `CATALOGS` map under the `centai` agent id. Orca 1.4.x has no extension
 * point that injects entries there (see
 * `docs/agent-catalogs-registration.md`), so this module is the
 * source-complete catalog for the moment that point lands.
 */
Object.defineProperty(exports, "__esModule", { value: true });
exports.CENTAI_SESSION_OPTION_CATALOG = void 0;
const agent_choice_cli_apply_1 = require("./agent-choice-cli-apply");
const MODEL_APPLY = (0, agent_choice_cli_apply_1.agentChoiceCliApply)('centai', [{ kind: 'value', names: ['-m', '--model'], lift: 'separate-and-long-equals' }], '--model');
exports.CENTAI_SESSION_OPTION_CATALOG = (0, agent_choice_cli_apply_1.defineSessionOptionCatalog)('centai', {
    supportsWorkerLaunchPreferences: true,
    models: [
        { id: 'hy4-flash-free', label: 'HY4 Flash Free', isDefault: true, options: [] },
        { id: 'qwen3:8b-flash-free', label: 'Qwen 3.8 Flash Free', options: [] },
        { id: 'qwen3:14b-free', label: 'Qwen 3.14B Free', options: [] },
        { id: 'qwen3:32b-free', label: 'Qwen 3.32B Free', options: [] }
    ],
    modelApply: MODEL_APPLY,
    unknownModelOptions: [],
    // Cent AI exposes an OpenAI-style /v1/models endpoint; costTier 0 marks the free pool.
    listModels: {
        command: 'curl -sS -H "Authorization: Bearer $CENTAI_API_KEY" https://api.cent.ai/v1/models',
        parse: (stdout) => agent_choice_cli_apply_1.parseJsonModels.call(null, stdout)
    }
});
