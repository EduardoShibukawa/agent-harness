"use strict";
/**
 * Shared pieces for the WS4 agent-session option catalogs.
 *
 * These mirror the two Orca contracts a catalog depends on, so the modules here
 * are source-complete and testable outside the app bundle:
 *
 * 1. `agentChoiceCliApply` — declares how a picker choice becomes launch argv
 *    and how a conflicting launch flag is removed (see
 *    `out/shared/agent-launch/choices/agent-choice-cli-apply.js` in the Orca
 *    app bundle). We re-implement the `value`-kind subset used by these
 *    catalogs instead of reaching into the app bundle, which keeps the modules
 *    loadable by plain `require()` in tests and by the future extension point
 *    alike.
 * 2. The session option catalog shape — `models`, `modelApply`,
 *    `unknownModelOptions`, `listModels` (see
 *    `out/shared/agent-session/options/agent-session-option-catalog.js`).
 */
Object.defineProperty(exports, "__esModule", { value: true });
exports.agentChoiceCliApply = agentChoiceCliApply;
exports.defineSessionOptionCatalog = defineSessionOptionCatalog;
exports.parseJsonModels = parseJsonModels;
exports.parseJsonLines = parseJsonLines;
/** Options that always consume a dash-leading value for these agents. */
const REQUIRED_VALUE_OPTIONS = {
    dsh: ['--model', '-m', '--provider', '--profile', '--session'],
    omp: ['--model', '-m', '--thinking', '--provider'],
    centai: ['--model', '-m', '--provider'],
    deepseek: ['--model', '-m', '--provider']
};
/** `lift: 'separate-and-long-equals'` semantics for the value form. */
function removeAgentArgOption(tokens, aliases, required) {
    const kept = [];
    let cursor = 0;
    while (cursor < tokens.length) {
        const token = tokens[cursor];
        const match = aliases.find((alias) => token === alias || token.startsWith(`${alias}=`));
        if (!match) {
            kept.push(token);
            cursor += 1;
            continue;
        }
        // `--model=deepseek-chat` is one token; `--model deepseek-chat` is two.
        if (token.includes('=')) {
            cursor += 1;
        }
        else {
            const next = tokens[cursor + 1];
            const consumesNext = next !== undefined && (required.includes(match) || !next.startsWith('-'));
            cursor += consumesNext ? 2 : 1;
        }
    }
    return kept;
}
function configString(value) {
    const text = String(value);
    return /^[A-Za-z_][A-Za-z0-9_./:-]*$/.test(text) ? text : JSON.stringify(text);
}
/**
 * Declares the launch argv encoding for one choice and the removal of a
 * conflicting flag, matching Orca's `agentChoiceCliApply` for `value` forms.
 */
function agentChoiceCliApply(agent, forms, emitted) {
    const encoder = forms.find((form) => form.names.includes(emitted)) ?? forms[0];
    if (encoder.kind !== 'value') {
        throw new Error(`agentChoiceCliApply: unsupported form kind ${String(encoder.kind)}`);
    }
    return {
        cli: forms,
        launchArgs: (value, trailing = []) => [emitted, String(value), ...trailing],
        removeAgentArgs: (tokens) => removeAgentArgOption(tokens, encoder.names, REQUIRED_VALUE_OPTIONS[agent] ?? [])
    };
}
/** Attaches the shared launch/removal behavior to a catalog literal. */
function defineSessionOptionCatalog(agent, catalog) {
    return Object.freeze({ ...catalog, modelApply: agentChoiceCliApply(agent, catalog.modelApply.cli, emittedFlag(catalog.modelApply.cli)) });
}
function emittedFlag(forms) {
    const value = forms.find((form) => form.kind === 'value');
    if (!value) {
        throw new Error('defineSessionOptionCatalog: modelApply needs a value form');
    }
    return value.names.find((name) => name.startsWith('--')) ?? value.names[0];
}
/** `{ "data": [ ... ] }` model lists (OpenAI-style /v1/models responses). */
function parseJsonModels(stdout) {
    const parsed = JSON.parse(stdout);
    const rows = Array.isArray(parsed) ? parsed : parsed.data;
    if (!Array.isArray(rows)) {
        throw new Error('parseJsonModels: expected an array or {data: [...]}');
    }
    return rows.map((row) => ({ id: String(row.id), label: String(row.label ?? row.id), options: [] }));
}
/** One JSON object per line (NDJSON) model lists. */
function parseJsonLines(stdout) {
    return stdout
        .trim()
        .split('\n')
        .filter((line) => line.trim().length > 0)
        .map((line) => {
        const row = JSON.parse(line);
        return { id: String(row.id), label: String(row.label ?? row.id), options: [] };
    });
}
