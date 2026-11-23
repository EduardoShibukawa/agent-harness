"use strict";
/**
 * Contract tests for the WS4 agent catalogs (node:test, zero dependencies).
 *
 * Run: bun test harness/agent-catalogs/catalog.test.js   (or: node --test harness/agent-catalogs/catalog.test.js)
 *
 * What is asserted (behavior, not source text):
 *  - each catalog exports the Orca session-option-catalog shape;
 *  - modelApply encodes `--model <value>` and removes conflicting flags;
 *  - listModels parses the documented discovery output of each provider;
 *  - every seeded model id is well-formed and has exactly one default.
 */
const test = require('node:test');
const assert = require('node:assert/strict');
const { CENTAI_SESSION_OPTION_CATALOG } = require('./agent-session-option-catalog-centai.js');
const { DSH_SESSION_OPTION_CATALOG } = require('./agent-session-option-catalog-dsh.js');
const { DEEPSEEK_SESSION_OPTION_CATALOG } = require('./agent-session-option-catalog-deepseek.js');
const { agentChoiceCliApply } = require('./agent-choice-cli-apply.js');
const CATALOGS = {
    centai: CENTAI_SESSION_OPTION_CATALOG,
    dsh: DSH_SESSION_OPTION_CATALOG,
    deepseek: DEEPSEEK_SESSION_OPTION_CATALOG
};
test('each catalog exposes the Orca session-option catalog shape', () => {
    for (const [agent, catalog] of Object.entries(CATALOGS)) {
        assert.equal(catalog.supportsWorkerLaunchPreferences, true, `${agent} must support worker launch preferences`);
        assert.ok(Array.isArray(catalog.models) && catalog.models.length >= 2, `${agent} must seed at least two models`);
        assert.equal(typeof catalog.modelApply.launchArgs, 'function', `${agent} modelApply.launchArgs`);
        assert.equal(typeof catalog.modelApply.removeAgentArgs, 'function', `${agent} modelApply.removeAgentArgs`);
        assert.ok(Array.isArray(catalog.unknownModelOptions), `${agent} unknownModelOptions`);
        assert.equal(typeof catalog.listModels.command, 'string', `${agent} listModels.command`);
        assert.equal(typeof catalog.listModels.parse, 'function', `${agent} listModels.parse`);
    }
});
test('each catalog seeds exactly one default model', () => {
    for (const [agent, catalog] of Object.entries(CATALOGS)) {
        const defaults = catalog.models.filter((model) => model.isDefault === true);
        assert.equal(defaults.length, 1, `${agent} needs exactly one default model`);
        for (const model of catalog.models) {
            assert.match(model.id, /^[a-z0-9][a-z0-9.:-]*$/i, `${agent} model id ${model.id}`);
            assert.ok(model.label.length > 0, `${agent} model ${model.id} label`);
            assert.deepEqual(model.options, [], `${agent} model ${model.id} options`);
        }
    }
});
test('modelApply encodes --model <value> and preserves trailing argv', () => {
    for (const [agent, catalog] of Object.entries(CATALOGS)) {
        const encoded = catalog.modelApply.launchArgs('qwen3:8b-flash-free', ['--profile', 'dsh-tui']);
        assert.deepEqual(encoded, ['--model', 'qwen3:8b-flash-free', '--profile', 'dsh-tui'], `${agent} launchArgs`);
    }
});
test('modelApply removes conflicting -m/--model flags from existing argv', () => {
    for (const [agent, catalog] of Object.entries(CATALOGS)) {
        const remove = catalog.modelApply.removeAgentArgs;
        assert.deepEqual(remove(['dsh-tui', '.', '-m', 'old-model']), ['dsh-tui', '.'], `${agent} separate -m`);
        assert.deepEqual(remove(['dsh-tui', '.', '--model=old-model']), ['dsh-tui', '.'], `${agent} long-equals --model`);
        assert.deepEqual(remove(['dsh-tui', '.', '--model', 'old-model', '--verbose']), ['dsh-tui', '.', '--verbose'], `${agent} separate --model consumes its value`);
        assert.deepEqual(remove(['dsh-tui', '.', '--profile', 'x']), ['dsh-tui', '.', '--profile', 'x'], `${agent} keeps unrelated flags`);
    }
});
test('removeAgentArgs keeps the terminator and prompt after --', () => {
    const remove = DSH_SESSION_OPTION_CATALOG.modelApply.removeAgentArgs;
    assert.deepEqual(remove(['dsh-tui', '.', '-m', 'old', '--', 'run the tests']), ['dsh-tui', '.', '--', 'run the tests']);
});
test('centai discovery parses an OpenAI-style /v1/models payload', () => {
    const payload = JSON.stringify({
        object: 'list',
        data: [
            { id: 'qwen3:8b-flash-free', object: 'model', owned_by: 'cent' },
            { id: 'qwen3:32b-free', object: 'model', owned_by: 'cent' }
        ]
    });
    const rows = CENTAI_SESSION_OPTION_CATALOG.listModels.parse(payload);
    assert.deepEqual(rows.map((row) => row.id), ['qwen3:8b-flash-free', 'qwen3:32b-free']);
    assert.deepEqual(rows[0].options, []);
});
test('dsh discovery parses NDJSON rows and tolerates an empty stream', () => {
    const rows = DSH_SESSION_OPTION_CATALOG.listModels.parse('{"id":"deepseek-chat"}\n{"id":"deepseek-coder"}\n');
    assert.deepEqual(rows.map((row) => row.id), ['deepseek-chat', 'deepseek-coder']);
    assert.deepEqual(DSH_SESSION_OPTION_CATALOG.listModels.parse(''), []);
    assert.deepEqual(DSH_SESSION_OPTION_CATALOG.listModels.parse('\n'), []);
});
test('deepseek discovery filters foreign provider rows out of NDJSON', () => {
    const rows = DEEPSEEK_SESSION_OPTION_CATALOG.listModels.parse('{"id":"gpt-5"}\n{"id":"deepseek-chat"}\n{"id":"deepseek-reasoner"}\n');
    assert.deepEqual(rows.map((row) => row.id), ['deepseek-chat', 'deepseek-reasoner']);
});
test('discovery commands stay keyless-safe and reference only installed CLIs or env auth', () => {
    assert.match(CENTAI_SESSION_OPTION_CATALOG.listModels.command, /CENTAI_API_KEY/);
    assert.match(CENTAI_SESSION_OPTION_CATALOG.listModels.command, /https:\/\/api\.cent\.ai\/v1\/models/);
    assert.match(DSH_SESSION_OPTION_CATALOG.listModels.command, /^dsh-tui models list --json/);
    assert.match(DEEPSEEK_SESSION_OPTION_CATALOG.listModels.command, /^omp models --json/);
    for (const catalog of Object.values(CATALOGS)) {
        assert.doesNotMatch(catalog.listModels.command, /sk-[A-Za-z0-9]/, 'no hardcoded API keys');
    }
});
test('agentChoiceCliApply rejects non-value forms instead of mis-encoding them', () => {
    assert.throws(() => agentChoiceCliApply('dsh', [{ kind: 'settings', names: ['--model'] }], '--model'), /unsupported form kind/);
});
test('catalog ids do not collide across providers', () => {
    const seen = new Map();
    for (const [agent, catalog] of Object.entries(CATALOGS)) {
        for (const model of catalog.models) {
            const key = `${agent}:${model.id}`;
            assert.ok(!seen.has(key), `duplicate model row ${key}`);
            seen.set(key, true);
        }
    }
});
