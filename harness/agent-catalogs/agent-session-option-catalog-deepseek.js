"use strict";
/**
 * DeepSeek API session option catalog (chat / coder / reasoner).
 *
 * Distinct from the `dsh` harness catalog: these rows are the DeepSeek API
 * model IDs an OMP- or OpenAI-compatible provider exposes, reached through
 * `omp models --json` when OMP is installed. The catalog targets the `omp`
 * agent id because that is the launch path that accepts `--model` today.
 */
Object.defineProperty(exports, "__esModule", { value: true });
exports.DEEPSEEK_SESSION_OPTION_CATALOG = void 0;
const agent_choice_cli_apply_1 = require("./agent-choice-cli-apply");
const MODEL_APPLY = (0, agent_choice_cli_apply_1.agentChoiceCliApply)('omp', [{ kind: 'value', names: ['-m', '--model'], lift: 'separate-and-long-equals' }], '--model');
// `omp models --json` prints NDJSON rows; keep only the DeepSeek family.
function parseDeepSeekModels(stdout) {
    return agent_choice_cli_apply_1.parseJsonLines
        .call(null, stdout)
        .filter((model) => model.id.startsWith('deepseek'));
}
exports.DEEPSEEK_SESSION_OPTION_CATALOG = (0, agent_choice_cli_apply_1.defineSessionOptionCatalog)('omp', {
    supportsWorkerLaunchPreferences: true,
    models: [
        { id: 'deepseek-chat', label: 'DeepSeek V3 Chat', isDefault: true, options: [] },
        { id: 'deepseek-coder', label: 'DeepSeek Coder', options: [] },
        { id: 'deepseek-reasoner', label: 'DeepSeek R1 Reasoner', options: [] }
    ],
    modelApply: MODEL_APPLY,
    unknownModelOptions: [],
    listModels: {
        command: 'omp models --json 2>/dev/null',
        parse: parseDeepSeekModels
    }
});
