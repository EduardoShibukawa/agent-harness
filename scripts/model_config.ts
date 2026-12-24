/**
 * One model config per repo (AH-I007-S01). `.github/models.yaml` names, for each use of a model in
 * CI, its provider, endpoint, model, the secret's name (never its value) and environment.
 *
 *   bun scripts/model_config.ts get <use> <field> [--root <dir>]
 *       prints one value (empty for null); exits 2 for an unknown use or field
 *   bun scripts/model_config.ts check [--root <dir>]
 *       validates the file against schemas/models_config.json and scans .github/workflows/*.yml
 *       for an inline endpoint, an inline model, or an *_API_KEY secret the file does not name;
 *       prints one `file:line: rule` per hit and exits 1 on any
 *
 * The schema is read from this script's own checkout, so llm-homelab checks its file with the
 * same rules. No provider is called and no secret is read.
 */
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const CONFIG = ".github/models.yaml";
const WORKFLOWS = ".github/workflows";
const SCHEMA = join(fileURLToPath(new URL(".", import.meta.url)), "..", "schemas", "models_config.json");

/** Hosts that serve model APIs; any https URL with /v1 counts too. */
export const PROVIDER_HOSTS = [
  "integrate.api.nvidia.com",
  "api.openai.com",
  "api.anthropic.com",
  "openrouter.ai",
  "api.together.xyz",
  "api.groq.com",
  "api.mistral.ai",
  "api.deepseek.com",
  "api.fireworks.ai",
  "generativelanguage.googleapis.com",
];
/** Placeholders a use may hold until the SPEC that picks its model lands. */
export const PLACEHOLDERS: Record<string, string> = {
  spec_judge: "TBD-AH-I006",
  review: "TBD-AH-I007-S03",
  executor: "TBD-AH-I007-S04",
};
/** Claude runs only where Q1 put them. */
const ANTHROPIC_USES = ["review", "executor"];
const LOOPBACK = /^https?:\/\/(localhost|127\.0\.0\.1)(:\d+)?(\/|$)/;

type Json = any;
export interface Hit {
  file: string;
  line: number;
  rule: string;
}
export const fmt = (h: Hit): string => `${h.file}:${h.line}: ${h.rule}`;

/** The subset of JSON Schema 2020-12 the config schema uses. Returns `path: problem` strings. */
export function validate(value: Json, schema: Json, root: Json = schema, path = ""): string[] {
  if (schema.$ref) return validate(value, root.$defs[schema.$ref.replace("#/$defs/", "")], root, path);
  const at = path || "(root)";
  const types: string[] = schema.type ? [schema.type].flat() : [];
  const kind = value === null ? "null" : Array.isArray(value) ? "array" : typeof value;
  if (types.length && !types.includes(kind)) return [`${at}: must be ${types.join(" or ")}`];
  if ("const" in schema && value !== schema.const) return [`${at}: must be ${JSON.stringify(schema.const)}`];
  if (schema.enum && !schema.enum.includes(value)) return [`${at}: must be one of ${schema.enum.join(", ")}`];
  const errors: string[] = [];
  if (kind === "string") {
    if (schema.pattern && !new RegExp(schema.pattern).test(value)) errors.push(`${at}: does not match ${schema.pattern}`);
    if (schema.minLength && value.length < schema.minLength) errors.push(`${at}: is empty`);
  }
  if (kind === "object") {
    const keys = Object.keys(value);
    if (schema.minProperties && keys.length < schema.minProperties) errors.push(`${at}: has no entries`);
    for (const k of schema.required ?? []) if (!(k in value)) errors.push(`${path ? `${path}.` : ""}${k}: is required`);
    for (const k of keys) {
      const p = path ? `${path}.${k}` : k;
      if (schema.propertyNames?.pattern && !new RegExp(schema.propertyNames.pattern).test(k)) errors.push(`${p}: bad name`);
      if (schema.properties?.[k]) errors.push(...validate(value[k], schema.properties[k], root, p));
      else if (schema.additionalProperties === false) errors.push(`${p}: is not allowed`);
      else if (typeof schema.additionalProperties === "object") errors.push(...validate(value[k], schema.additionalProperties, root, p));
    }
  }
  return errors;
}

/** Line of `uses.<use>.<field>` (or of the use, or 1) in the YAML text. */
function lineOf(text: string, path: string): number {
  const lines = text.split("\n");
  const [, use, field] = path.split(".");
  const u = use ? lines.findIndex((l) => l.startsWith(`  ${use}:`)) : -1;
  if (u < 0) return 1;
  if (field) {
    const f = lines.findIndex((l, i) => i > u && l.startsWith(`    ${field}:`));
    if (f > u && !lines.slice(u + 1, f).some((l) => /^ {2}\S/.test(l))) return f + 1;
  }
  return u + 1;
}

/** Rules beyond the schema: provider per use, loopback only for `local`, no OpenAI, placeholders. */
function useRules(name: string, use: Json): string[] {
  const errors: string[] = [];
  const url = typeof use.base_url === "string" ? use.base_url : "";
  if (use.provider === "anthropic" && !ANTHROPIC_USES.includes(name)) errors.push(`uses.${name}.provider: anthropic only for ${ANTHROPIC_USES.join(", ")}`);
  if (use.provider !== "anthropic" && !url) errors.push(`uses.${name}.base_url: is required for ${use.provider}`);
  if (LOOPBACK.test(url) && use.provider !== "local") errors.push(`uses.${name}.base_url: loopback endpoint on a non-local provider`);
  if (use.provider === "local" && url && !LOOPBACK.test(url)) errors.push(`uses.${name}.base_url: a local provider must use localhost or 127.0.0.1`);
  if (/api\.openai\.com/.test(url)) errors.push(`uses.${name}.base_url: api.openai.com endpoint (no OpenAI, Q6)`);
  if (typeof use.model === "string" && use.model.startsWith("TBD-") && PLACEHOLDERS[name] !== use.model)
    errors.push(`uses.${name}.model: placeholder ${use.model} not allowed for ${name}`);
  // The SPEC judge needs a second model for the day the first is retired (AH-I007-S08).
  if (name === "spec_judge" && !use.fallback_model) errors.push(`uses.${name}.fallback_model: is required`);
  if (name === "spec_judge" && use.fallback_model === use.model) errors.push(`uses.${name}.fallback_model: equals the primary model`);
  return errors;
}

export function loadConfig(root: string): { text: string; config: Json } {
  const text = readFileSync(join(root, CONFIG), "utf8");
  return { text, config: Bun.YAML.parse(text) ?? {} };
}

/** Schema and use rules on the config file. */
export function checkConfig(root: string): Hit[] {
  if (!existsSync(join(root, CONFIG))) return [{ file: CONFIG, line: 1, rule: "missing" }];
  let text: string;
  let config: Json;
  try {
    ({ text, config } = loadConfig(root));
  } catch (e) {
    return [{ file: CONFIG, line: 1, rule: `not valid YAML (${(e as Error).message})` }];
  }
  const schema = JSON.parse(readFileSync(SCHEMA, "utf8"));
  const errors = validate(config, schema);
  if (config && typeof config.uses === "object" && config.uses) for (const [k, u] of Object.entries(config.uses)) if (u && typeof u === "object") errors.push(...useRules(k, u));
  if (/api\.openai\.com/.test(text) && !errors.some((e) => e.includes("api.openai.com"))) errors.push("api.openai.com: endpoint (no OpenAI, Q6)");
  return errors.map((e) => ({ file: CONFIG, line: lineOf(text, e.split(":")[0]), rule: `schema: ${e}` }));
}

/** A YAML line without its comment (a `#` at the start or after a space, outside quotes). */
function code(line: string): string {
  let quote = "";
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quote) {
      if (c === quote) quote = "";
    } else if (c === '"' || c === "'") quote = c;
    else if (c === "#" && (i === 0 || /\s/.test(line[i - 1]))) return line.slice(0, i);
  }
  return line;
}

const literal = (v: string): boolean => {
  const s = v.trim().replace(/^["']|["']$/g, "");
  return s !== "" && !s.startsWith("$") && !s.startsWith("|") && !s.startsWith(">");
};

/** Hits in one workflow text: inline endpoints, inline models, unnamed *_API_KEY secrets. */
export function scanWorkflow(file: string, text: string, secrets: Set<string>): Hit[] {
  const hits: Hit[] = [];
  text.split("\n").forEach((raw, i) => {
    const line = i + 1;
    const add = (rule: string) => hits.push({ file, line, rule });
    if (/api\.openai\.com/.test(raw)) add("openai-endpoint: api.openai.com (no OpenAI, Q6)");
    const c = code(raw);
    for (const m of c.matchAll(/https:\/\/[^\s"'`)]+/g)) {
      const url = m[0];
      const host = url.slice(8).split(/[/:?#]/)[0];
      if (/\/v1(\/|$)/.test(url) || PROVIDER_HOSTS.includes(host)) add(`inline-endpoint: ${url} (read base_url from ${CONFIG})`);
    }
    // A YAML key (`model:`, `JUDGE_MODEL:`), not a shell default like `${MODEL:-x}`.
    const key = c.match(/^\s*(?:-\s+)?[A-Za-z0-9_-]*model\s*:\s*(.*)$/i);
    if (key && literal(key[1])) add(`inline-model: ${key[1].trim()} (read model from ${CONFIG})`);
    const flag = c.match(/--model(?:=|\s+)(\S+)/);
    if (flag && literal(flag[1])) add(`inline-model: --model ${flag[1]} (read model from ${CONFIG})`);
    for (const s of c.matchAll(/secrets(?:\.([A-Z0-9_]*_API_KEY)\b|\[\s*['"]([A-Z0-9_]*_API_KEY)['"]\s*\])/g)) {
      const name = s[1] ?? s[2];
      if (!secrets.has(name)) add(`unnamed-secret: ${name} (name it in ${CONFIG})`);
    }
  });
  return hits;
}

export function check(root: string): Hit[] {
  const hits = checkConfig(root);
  let secrets = new Set<string>();
  try {
    const uses = loadConfig(root).config?.uses ?? {};
    secrets = new Set(Object.values(uses).map((u: Json) => u?.secret).filter((s): s is string => typeof s === "string"));
  } catch {
    // reported by checkConfig
  }
  const dir = join(root, WORKFLOWS);
  if (existsSync(dir))
    for (const f of readdirSync(dir).filter((n) => /\.ya?ml$/.test(n)).sort())
      hits.push(...scanWorkflow(`${WORKFLOWS}/${f}`, readFileSync(join(dir, f), "utf8"), secrets));
  return hits;
}

/** The value of one field of one use; throws with exit code 2 on an unknown name. */
export function get(root: string, use: string, field: string): string {
  const fields = Object.keys(JSON.parse(readFileSync(SCHEMA, "utf8")).$defs.use.properties);
  const uses = loadConfig(root).config?.uses ?? {};
  if (!(use in uses)) throw Object.assign(new Error(`unknown use: ${use} (known: ${Object.keys(uses).join(", ")})`), { code: 2 });
  if (!fields.includes(field)) throw Object.assign(new Error(`unknown field: ${field} (known: ${fields.join(", ")})`), { code: 2 });
  const v = uses[use][field];
  return v === null || v === undefined ? "" : String(v);
}

function main(argv: string[]): number {
  const i = argv.indexOf("--root");
  const root = resolve(i >= 0 ? (argv[i + 1] ?? ".") : ".");
  const args = argv.filter((_, k) => k !== i && k !== i + 1 || i < 0);
  const [cmd, use, field] = args;
  if (cmd === "get" && use && field) {
    try {
      console.log(get(root, use, field));
      return 0;
    } catch (e) {
      console.error(`model_config: ${(e as Error).message}`);
      return (e as { code?: number }).code ?? 1;
    }
  }
  if (cmd === "check") {
    const hits = check(root);
    for (const h of hits) console.log(fmt(h));
    console.log(`AH_MODEL_CONFIG_CHECK ${JSON.stringify({ ok: hits.length === 0, hits: hits.length })}`);
    return hits.length ? 1 : 0;
  }
  console.error("usage: model_config.ts get <use> <field> [--root <dir>] | check [--root <dir>]");
  return 2;
}

if (import.meta.main) process.exit(main(process.argv.slice(2)));
