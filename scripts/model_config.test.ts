/**
 * One model config per repo (AH-I007-S01, AC-1 and AC-2). Each test runs on a copy of the fixture
 * repo in a private temp dir; nothing calls a provider.
 *
 * Run: bun test scripts/model_config.test.ts
 */
import { expect, test } from "bun:test";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const SCRIPT = join(ROOT, "scripts/model_config.ts");
const GOOD = join(ROOT, "tests/fixtures/model_config/good");
const TIMEOUT = 60_000;
const CFG = ".github/models.yaml";
const WF = ".github/workflows/live.yml";

/** A temp copy of the good repo, with optional edits to the config and the workflow. */
function repo(cfg: (s: string) => string = (s) => s, wf: (s: string) => string = (s) => s): string {
  const root = mkdtempSync(join(tmpdir(), "model-config-"));
  cpSync(GOOD, root, { recursive: true });
  for (const [f, edit] of [[CFG, cfg], [WF, wf]] as const) writeFileSync(join(root, f), edit(readFileSync(join(root, f), "utf8")));
  return root;
}

function run(root: string, args: string[]): { code: number; out: string; err: string } {
  const p = Bun.spawnSync(["bun", SCRIPT, ...args, "--root", root], { stdout: "pipe", stderr: "pipe" });
  return { code: p.exitCode ?? -1, out: p.stdout.toString(), err: p.stderr.toString() };
}

/** `check` exits 1 and prints exactly one hit, at `where`, naming `rule`. */
function fails(root: string, where: string, rule: string): void {
  const r = run(root, ["check"]);
  expect(r.code).toBe(1);
  const hits = r.out.split("\n").filter((l) => /^\.github\/\S+:\d+: /.test(l));
  expect(hits.length).toBe(1);
  expect(hits[0]).toStartWith(`${where}: `);
  expect(hits[0]).toContain(rule);
  rmSync(root, { recursive: true, force: true });
}

const step = (line: string) => (s: string) => s.replace("          REPORT:", `${line}\n          REPORT:`);

test("AH-I007-S01:AC-1 check passes a good repo and names file and line for each planted defect", () => {
  const good = run(repo(), ["check"]);
  expect(good.out).toContain('"ok":true');
  expect(good.code).toBe(0);
  // Inline endpoint, inline model (key and flag), unnamed secret: workflow file and line.
  fails(repo(undefined, step("          BASE2: https://integrate.api.nvidia.com/v1")), `${WF}:18`, "inline-endpoint");
  fails(repo(undefined, step("          JUDGE_MODEL: nvidia/nemotron-3-ultra-550b-a55b")), `${WF}:18`, "inline-model");
  fails(repo(undefined, (s) => s.replace('--model "$MODEL"', "--model qwen/qwen4-35b-a3b")), `${WF}:19`, "inline-model: --model");
  // A shell default that names a model variable is not an inline model.
  expect(run(repo(undefined, (s) => s.replace('--model "$MODEL"', '--model "${MODEL:-$FALLBACK}"')), ["check"]).code).toBe(0);
  fails(repo(undefined, step("          GROQ_API_KEY: ${{ secrets.GROQ_API_KEY }}")), `${WF}:18`, "unnamed-secret: GROQ_API_KEY");
  // Loopback URL on a non-local provider, provider openai, an api.openai.com endpoint.
  fails(repo((s) => s.replace("base_url: https://integrate.api.nvidia.com/v1\n    model: nvidia/nemotron-3-ultra", "base_url: http://localhost:8011/v1\n    model: nvidia/nemotron-3-ultra")), `${CFG}:6`, "loopback endpoint on a non-local provider");
  fails(repo((s) => s.replace("provider: nvidia", "provider: openai")), `${CFG}:5`, "uses.live.provider: must be one of");
  const wfOpenai = run(repo(undefined, step("          OTHER: https://api.openai.com/v1")), ["check"]);
  expect(wfOpenai.code).toBe(1);
  expect(wfOpenai.out).toContain(`${WF}:18: openai-endpoint: api.openai.com`);
  const openai = run(repo((s) => s.replace("https://integrate.api.nvidia.com/v1\n    model: nvidia/nemotron-3-ultra", "https://api.openai.com/v1\n    model: nvidia/nemotron-3-ultra")), ["check"]);
  expect(openai.code).toBe(1);
  expect(openai.out).toContain(`${CFG}:6: schema: uses.live.base_url: api.openai.com endpoint`);
  // A file that breaks the schema: missing field, unknown field, bad version, placeholder elsewhere.
  fails(repo((s) => s.replace("    why: a live test\n", "")), `${CFG}:4`, "uses.live.why: is required");
  fails(repo((s) => s.replace("    why: a live test\n", "    why: a live test\n    api_key: x\n")), `${CFG}:11`, "uses.live.api_key: is not allowed");
  fails(repo((s) => s.replace("version: 1", "version: 2")), `${CFG}:1`, "version: must be 1");
  fails(repo((s) => s.replace("model: llmh", "model: TBD-AH-I006")), `${CFG}:14`, "placeholder TBD-AH-I006 not allowed for dogfood_local");
}, TIMEOUT);

test("AH-I007-S01:AC-2 get prints the field for a known use and exits 2 for an unknown use or field", () => {
  const root = repo();
  expect(run(root, ["get", "live", "model"])).toMatchObject({ code: 0, out: "nvidia/nemotron-3-ultra-550b-a55b\n" });
  expect(run(root, ["get", "live", "secret"])).toMatchObject({ code: 0, out: "OPENAI_API_KEY\n" });
  expect(run(root, ["get", "dogfood_local", "secret"])).toMatchObject({ code: 0, out: "\n" });
  const use = run(root, ["get", "nope", "model"]);
  expect(use.code).toBe(2);
  expect(use.err).toContain("unknown use: nope");
  expect(use.out).toBe("");
  const field = run(root, ["get", "live", "api_key"]);
  expect(field.code).toBe(2);
  expect(field.err).toContain("unknown field: api_key");
  rmSync(root, { recursive: true, force: true });
}, TIMEOUT);

test("AH-I007-S08:AC-2 check fails when spec_judge has no fallback_model or one equal to the primary", () => {
  fails(repo((s) => s.replace("    fallback_model: qwen/qwen4-35b-a3b\n", "")), `${CFG}:18`, "uses.spec_judge.fallback_model: is required");
  fails(repo((s) => s.replace("fallback_model: qwen/qwen4-35b-a3b", "fallback_model: TBD-AH-I006")), `${CFG}:22`, "equals the primary model");
}, TIMEOUT);
