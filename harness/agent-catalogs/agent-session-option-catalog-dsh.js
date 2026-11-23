"use strict";
/**
 * dsh (DeepSeek Harness) session option catalog.
 *
 * `dsh` is already a built-in Orca agent (`TUI_AGENT_CONFIG.dsh`, detect
 * command `dsh-tui`); this catalog supplies its picker models and the
 * `--model` launch encoding. Model discovery goes through the dsh TUI CLI:
 * `dsh-tui models list --json`. The bundled adapter validates a specific set
 * of DSH runtime versions, so callers must tolerate a non-zero exit and fall
 * back to the static seed rows below.
 */
Object.defineProperty(exports, "__esModule", { value: true });
exports.DSH_SESSION_OPTION_CATALOG = void 0;
const agent_choice_cli_apply_1 = require("./agent-choice-cli-apply");
const MODEL_APPLY = (0, agent_choice_cli_apply_1.agentChoiceCliApply)('dsh', [{ kind: 'value', names: ['-m', '--model'], lift: 'separate-and-long-equals' }], '--model');
// dsh-tui reports model rows as NDJSON; unknown shapes fall back to the id.
function parseDshModels(stdout) {
    const rows = agent_choice_cli_apply_1.parseJsonLines.call(null, stdout);
    return rows.length > 0 ? rows : [];
}
exports.DSH_SESSION_OPTION_CATALOG = (0, agent_choice_cli_apply_1.defineSessionOptionCatalog)('dsh', {
    supportsWorkerLaunchPreferences: true,
    models: [
        { id: 'deepseek-chat', label: 'DeepSeek Chat', isDefault: true, options: [] },
        { id: 'deepseek-coder', label: 'DeepSeek Coder', options: [] }
    ],
    modelApply: MODEL_APPLY,
    unknownModelOptions: [],
    listModels: {
        command: 'dsh-tui models list --json 2>/dev/null || printf \'%s\\n\' \'{"id":"deepseek-chat"}\' \'{"id":"deepseek-coder"}\'',
        parse: parseDshModels
    }
});
