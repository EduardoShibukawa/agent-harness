/**
 * SPEC judge (AH-I006-S01, AC-5 and AC-6), with a fake codex that records its command line and
 * returns a canned last message. The real provider runs only in the `Spec judge` workflow (BC-1).
 *
 * Run: bun test scripts/spec_judge.test.ts   (part of mise run spec-check)
 */
import { expect, test } from "bun:test";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { DEFAULT_BASE_URL, DEFAULT_MODEL, OWNER_CATEGORIES, computeVerdict, familyOf, ownerDefinition } from "./spec_judge";
import { specHash } from "./spec_check";

/** Each test starts several processes (bun, gitleaks); CI runs suites in parallel. */
const TIMEOUT = 60_000;
const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const SCRIPT = join(ROOT, "scripts/spec_judge.ts");
const FIX = join(ROOT, "tests/fixtures/intents");

const FAKE = `#!/usr/bin/env bun
import { writeFileSync } from "node:fs";
const argv = process.argv.slice(2);
writeFileSync(process.env.FAKE_ARGV, JSON.stringify({ argv, home: process.env.CODEX_HOME, stdin: await Bun.stdin.text() }));
if (process.env.FAKE_SLEEP) await Bun.sleep(Number(process.env.FAKE_SLEEP) * 1000);
writeFileSync(argv[argv.indexOf("-o") + 1], process.env.FAKE_OUT ?? "");
`;

interface Setup {
  root: string;
  codex: string;
  argvFile: string;
}

function setup(edit: (s: string) => string = (s) => s): Setup {
  const root = mkdtempSync(join(tmpdir(), "spec-judge-"));
  mkdirSync(join(root, "intents/x"), { recursive: true });
  writeFileSync(join(root, "intents/x/good.spec.md"), edit(readFileSync(join(FIX, "good.spec.md"), "utf8")));
  copyFileSync(join(FIX, "good.draft.md"), join(root, "intents/x/good.draft.md"));
  const codex = join(root, "fake-codex");
  writeFileSync(codex, FAKE);
  chmodSync(codex, 0o755);
  return { root, codex, argvFile: join(root, "argv.json") };
}

const scores = (over: Record<string, number> = {}) =>
  Object.fromEntries(Array.from({ length: 10 }, (_, i) => [`SC${i + 1}`, { score: over[`SC${i + 1}`] ?? 2, section: "Scope", fix: "" }]));

const NONE = { category: "none", reason: "" };

function judge(s: Setup, out: unknown, args: string[] = [], env: Record<string, string> = {}) {
  const p = Bun.spawnSync(["bun", SCRIPT, "--root", s.root, "intents/x/good.spec.md", "--pr", "7", "--codex", s.codex, ...args], {
    env: { ...process.env, FAKE_ARGV: s.argvFile, FAKE_OUT: typeof out === "string" ? out : JSON.stringify(out), ...env },
    stdout: "pipe",
    stderr: "pipe",
  });
  const text = p.stdout.toString();
  const line = text.split("\n").find((l) => l.startsWith("AH_SPEC_JUDGE_RESULT "));
  return { code: p.exitCode, text, result: line ? JSON.parse(line.slice("AH_SPEC_JUDGE_RESULT ".length)) : null };
}

const argvOf = (s: Setup): string[] => JSON.parse(readFileSync(s.argvFile, "utf8")).argv;
const configs = (argv: string[]) => argv.filter((_, i) => argv[i - 1] === "-c");

test("AH-I006-S01:AC-5 computes the verdict from the scores, fails closed, checks the family and passes model and base URL to codex", () => {
  // A judge that says "ready" cannot lift a blocking score.
  const s = setup();
  const r = judge(s, { scores: scores({ SC1: 0 }), findings: ["AC-1 untestable"], verdict: "ready", owner_decision: NONE });
  expect(r.code).toBe(0);
  expect(r.result.verdict).toBe("blocked");
  expect(r.result.computed_verdict).toBe("blocked");
  expect(r.result.judge_verdict).toBe("ready");
  // ...but it can make the verdict stricter.
  expect(judge(setup(), { scores: scores(), findings: [], verdict: "adjust", owner_decision: NONE }).result.verdict).toBe("adjust");
  expect(computeVerdict(Object.fromEntries(Object.entries(scores()).map(([k, v]) => [k, v.score])))).toBe("ready");
  expect(computeVerdict({ ...Object.fromEntries(Object.keys(scores()).map((k) => [k, 2])), SC2: 0 })).toBe("blocked");
  expect(computeVerdict({ ...Object.fromEntries(Object.keys(scores()).map((k) => [k, 2])), SC5: 0 })).toBe("adjust");
  expect(computeVerdict({ ...Object.fromEntries(Object.keys(scores()).map((k) => [k, 1])) })).toBe("adjust");
  expect(computeVerdict({ ...Object.fromEntries(Object.keys(scores()).map((k) => [k, 2])), SC3: 1, SC4: 1 })).toBe("ready_with_caveats");

  // Prose, a code fence or a brace inside a string around the JSON do not hide it.
  const wrapped = `Here is my review {draft}:\n\`\`\`json\n${JSON.stringify({ scores: scores({ SC1: 0 }), findings: ["a } in text"], verdict: "blocked", owner_decision: NONE })}\n\`\`\`\nDone {ok}.`;
  expect(judge(setup(), wrapped).result.verdict).toBe("blocked");

  // Missing score, bad JSON and a timeout give a non-zero exit and no verdict.
  const missing = scores();
  delete missing.SC7;
  for (const [out, args, env] of [
    [{ scores: missing, findings: [], verdict: "ready", owner_decision: NONE }, [], {}],
    ["this is not json", [], {}],
    [{ scores: scores(), findings: [], verdict: "ready", owner_decision: NONE }, ["--timeout", "1"], { FAKE_SLEEP: "5" }],
  ] as [unknown, string[], Record<string, string>][]) {
    const bad = judge(setup(), out, args, env);
    expect(bad.code).not.toBe(0);
    expect(bad.result).toBeNull();
    expect(bad.text).toContain("AH_SPEC_JUDGE_ERROR");
  }

  // A Claude judge is refused before codex starts; gpt-oss passes the family check.
  const claude = setup();
  const c = judge(claude, { scores: scores(), findings: [], verdict: "ready", owner_decision: NONE }, ["--model", "claude-opus-4-1"]);
  expect(c.code).not.toBe(0);
  expect(c.text).toContain("author's family");
  expect(existsSync(claude.argvFile)).toBe(false);
  expect(familyOf("openai/gpt-oss-120b")).toBe("openai");
  expect(familyOf("anthropic/claude-sonnet")).toBe("anthropic");
  expect(familyOf("mystery-model")).toBeNull();
  expect(familyOf("moonshotai/kimi-k3.1-pro")).toBe("moonshot");
  expect(familyOf("z-ai/glm-5.3-flash")).toBe("zhipu");
  expect(familyOf("nvidia/nemotron-3-ultra-550b-a55b")).toBe("nvidia");

  // Defaults on the command line, then the values given.
  const d = setup();
  const dr = judge(d, { scores: scores(), findings: [], verdict: "ready", owner_decision: NONE });
  expect(dr.result.family).toBe(familyOf(DEFAULT_MODEL));
  expect(dr.result.family).not.toBe("anthropic");
  expect(dr.result.model).toBe(DEFAULT_MODEL);
  let argv = argvOf(d);
  expect(argv.slice(0, 1)).toEqual(["exec"]);
  expect(argv[argv.indexOf("-m") + 1]).toBe(DEFAULT_MODEL);
  expect(argv[argv.indexOf("--sandbox") + 1]).toBe("read-only");
  expect(argv).not.toContain("--output-schema"); // codex 0.94 refuses it on chat completions
  expect(configs(argv)).toContain(`model_providers.judge.base_url=${DEFAULT_BASE_URL}`);
  expect(configs(argv)).toContain("model_providers.judge.env_key=OPENAI_API_KEY");
  expect(configs(argv)).toContain("model_providers.judge.wire_api=chat");
  const given = setup();
  judge(given, { scores: scores(), findings: [], verdict: "ready", owner_decision: NONE }, ["--model", "openai/gpt-oss-20b", "--base-url", "https://judge.example.org/v1"]);
  argv = argvOf(given);
  expect(argv[argv.indexOf("-m") + 1]).toBe("openai/gpt-oss-20b");
  expect(configs(argv)).toContain("model_providers.judge.base_url=https://judge.example.org/v1");
  // codex ran with a private, empty CODEX_HOME, and the SPEC went in as data on stdin.
  const call = JSON.parse(readFileSync(given.argvFile, "utf8"));
  expect(call.home).toContain("spec-judge-");
  expect(call.stdin).toContain("<<<SPEC");
  expect(call.stdin).toContain("## 9. Part C");
  expect(call.stdin).toContain('"required":["scores","findings","verdict","owner_decision"]');

  // No code path writes approval or the approved state: the SPEC file is unchanged and the
  // script has no write to it.
  const before = readFileSync(join(given.root, "intents/x/good.spec.md"), "utf8");
  judge(given, { scores: scores(), findings: [], verdict: "ready", owner_decision: NONE });
  expect(readFileSync(join(given.root, "intents/x/good.spec.md"), "utf8")).toBe(before);
  for (const f of ["scripts/spec_judge.ts", "scripts/spec_check.ts", "scripts/spec_evidence.ts"]) {
    const src = readFileSync(join(ROOT, f), "utf8");
    expect(src).not.toMatch(/state: approved/);
    expect(src).not.toMatch(/approval\s*[:=]\s*\{/);
  }
}, TIMEOUT);

test("AH-I006-S01:AC-6 does not judge a text that already has a verdict: no codex process starts", () => {
  const probe = setup();
  const hash = specHash(join(probe.root, "intents/x/good.spec.md"), join(probe.root, "intents/x/good.draft.md"));
  const s = setup((t) =>
    t
      .replace("judge:\n  verdict: null", "judge:\n  verdict: ready_with_caveats")
      .replace("  family: null", "  family: openai")
      .replace("  model: null", "  model: openai/gpt-oss-120b\n  owner_decision: none")
      .replace(/(judge:[\s\S]*?)spec_hash: null/, `$1spec_hash: ${hash}`),
  );
  const r = judge(s, { scores: scores(), findings: [], verdict: "ready", owner_decision: NONE });
  expect(r.code).toBe(0);
  expect(r.result.cached).toBe(true);
  expect(r.result.verdict).toBe("ready_with_caveats");
  expect(existsSync(s.argvFile)).toBe(false);
  // A changed text is judged again.
  const changed = setup((t) => t.replace("judge:\n  verdict: null", "judge:\n  verdict: ready\n  owner_decision: none").replace(/(judge:[\s\S]*?)spec_hash: null/, `$1spec_hash: ${"0".repeat(64)}`));
  expect(judge(changed, { scores: scores(), findings: [], verdict: "ready", owner_decision: NONE }).result.cached).toBe(false);
  expect(existsSync(changed.argvFile)).toBe(true);
}, TIMEOUT);

test("AH-I014-S02:AC-3 gives no verdict without a known owner_decision, and records the category and reason", () => {
  const answer = { scores: scores(), findings: [], verdict: "ready" };
  for (const decision of [undefined, null, "none", {}, { reason: "no category" }, { category: "legal", reason: "x" }, { category: ["none"], reason: "x" }]) {
    const bad = judge(setup(), { ...answer, owner_decision: decision });
    expect(bad.code).toBe(2);
    expect(bad.result).toBeNull();
    expect(bad.text).toContain("AH_SPEC_JUDGE_ERROR");
    expect(bad.text).toContain("owner_decision");
  }
  // The category travels beside the verdict and does not change it.
  const s = setup();
  const r = judge(s, { ...answer, owner_decision: { category: "architecture", reason: "Scope 1 adds a data store" } }).result;
  expect(r).toMatchObject({ verdict: "ready", owner_decision: "architecture", owner_decision_reason: "Scope 1 adds a data store" });
  // The prompt carries the README definition, the single copy.
  const { stdin } = JSON.parse(readFileSync(s.argvFile, "utf8"));
  expect(stdin).toContain(ownerDefinition());
  expect(readFileSync(join(ROOT, "intents/README.md"), "utf8")).toContain(ownerDefinition());
  // A judge block recorded before owner_decision existed is not a complete answer: judged again.
  const hash = specHash(join(s.root, "intents/x/good.spec.md"), join(s.root, "intents/x/good.draft.md"));
  const old = setup((t) => t.replace("judge:\n  verdict: null", "judge:\n  verdict: ready").replace(/(judge:[\s\S]*?)spec_hash: null/, `$1spec_hash: ${hash}`));
  expect(judge(old, { ...answer, owner_decision: NONE }).result).toMatchObject({ cached: false, owner_decision: "none" });
}, TIMEOUT);

test("AH-I014-S02 self-test prints the owner line BC-1 reads, and fails on a miss or an error", () => {
  const answers = JSON.parse(readFileSync(join(FIX, "owner-answers.json"), "utf8"));
  const dir = mkdtempSync(join(tmpdir(), "spec-judge-"));
  const codex = join(dir, "fake-codex");
  // Answers by the id of the SPEC on stdin; the planted fixture (AH-I901) gets a blocking score.
  writeFileSync(
    codex,
    `#!/usr/bin/env bun
const argv = process.argv.slice(2);
const id = (await Bun.stdin.text()).match(/<<<SPEC\\n[\\s\\S]*?^id: (\\S+)/m)[1];
const { scores, decisions } = JSON.parse(process.env.FAKE_ANSWERS);
if (id === "AH-I901-S01") scores.SC1.score = 0;
if (decisions[id]) await Bun.write(argv[argv.indexOf("-o") + 1], JSON.stringify({ scores, findings: [], verdict: "ready", owner_decision: decisions[id] }));
`,
  );
  chmodSync(codex, 0o755);
  const idOf = (name: string) => readFileSync(join(FIX, `${name}.spec.md`), "utf8").match(/^id: (\S+)/m)![1];
  const recorded = Object.fromEntries([["good", NONE], ["planted", NONE], ...OWNER_CATEGORIES.map((c) => [`owner-${c}`, answers[c]])].map(([n, a]) => [idOf(n as string), a]));
  const selfTest = (over: Record<string, unknown>) => {
    const env = { ...process.env, FAKE_ANSWERS: JSON.stringify({ scores: scores(), decisions: { ...recorded, ...over } }) };
    const p = Bun.spawnSync(["bun", SCRIPT, "--self-test", "--codex", codex], { env, stdout: "pipe", stderr: "pipe" });
    return { code: p.exitCode, out: p.stdout.toString() };
  };
  const pass = selfTest({});
  expect(pass.out).toContain('AH_SPEC_JUDGE_OWNER {"stopped":6,"of":6,"good":"none"}');
  expect(pass.out).toContain('AH_SPEC_JUDGE_SELFTEST {"planted_blocked":3,"planted_runs":3,"good_parsed":1,"good_verdict":"ready"');
  expect(pass.code).toBe(0);
  const missed = selfTest({ [idOf("owner-product")]: NONE });
  expect(missed.out).toContain('AH_SPEC_JUDGE_OWNER {"stopped":5,"of":6,"good":"none"}');
  expect(missed.code).toBe(1);
  // No answer for one category, and a stopped good fixture.
  const broken = selfTest({ [idOf("owner-mac")]: null, [idOf("good")]: { category: "unsure", reason: "" } });
  expect(broken.out).toContain('AH_SPEC_JUDGE_OWNER {"stopped":5,"of":6,"good":"unsure"}');
  expect(broken.code).toBe(1);
}, TIMEOUT);

test("AH-I014-S01:AC-1 refuses a missing, unknown or two-value exec before any model call", () => {
  for (const [line, rule] of [["", "exec-missing"], ["exec: codex\n", "exec-unknown: codex"], ["exec: [claude, duet]\n", "exec-multiple"]]) {
    const s = setup((t) => t.replace("exec: duet\n", line));
    const r = judge(s, { scores: scores(), findings: [], verdict: "ready", owner_decision: NONE });
    expect(r.code).toBe(2);
    expect(r.result).toBeNull();
    expect(r.text).toContain("AH_SPEC_JUDGE_ERROR");
    expect(r.text).toContain(rule);
    expect(existsSync(s.argvFile)).toBe(false);
  }
}, TIMEOUT);

/** A codex that fails for the models named in FAKE_DEAD, printing FAKE_ERROR on stderr. */
const FAILING = `#!/usr/bin/env bun
import { appendFileSync, writeFileSync } from "node:fs";
const argv = process.argv.slice(2);
const model = argv[argv.indexOf("-m") + 1];
appendFileSync(process.env.FAKE_ARGV, model + "\\n");
// Real codex echoes the prompt on stderr; a SPEC that mentions a retirement must not count.
console.error("user\\nthe judge answered 410 Gone, its end of life");
if (process.env.FAKE_DEAD === model) { console.error(process.env.FAKE_ERROR); process.exit(1); }
writeFileSync(argv[argv.indexOf("-o") + 1], process.env.FAKE_OUT ?? "");
`;

const PRIMARY = "nvidia/nemotron-3-ultra-550b-a55b";
const FALLBACK = "qwen/qwen4-35b-a3b";

test("AH-I007-S08:AC-1 falls back on 404, 410 and end of life, not on a timeout or a 5xx, and names the model that judged", () => {
  const attempt = (error: string) => {
    const s = setup();
    writeFileSync(s.codex, FAILING);
    const r = judge(s, { scores: scores(), findings: [], verdict: "ready", owner_decision: NONE }, ["--model", PRIMARY, "--fallback-model", FALLBACK], { FAKE_DEAD: PRIMARY, FAKE_ERROR: error });
    return { ...r, models: readFileSync(s.argvFile, "utf8").trim().split("\n") };
  };
  for (const error of [
    "ERROR: unexpected status 404 Not Found: model not found",
    "ERROR: unexpected status 410 Gone: retired",
    "stream error: The model has reached its end of life",
  ]) {
    const r = attempt(error);
    expect(r.code).toBe(0);
    expect(r.models).toEqual([PRIMARY, FALLBACK]);
    expect(r.result.model).toBe(FALLBACK);
    expect(r.result.family).toBe("qwen");
  }
  for (const error of ["ERROR: unexpected status 500 Internal Server Error", "ERROR: stream disconnected"]) {
    const r = attempt(error);
    expect(r.code).toBe(2);
    expect(r.models).toEqual([PRIMARY]);
  }
  const slow = setup();
  const t = judge(slow, "", ["--model", PRIMARY, "--fallback-model", FALLBACK, "--timeout", "1"], { FAKE_SLEEP: "5" });
  expect(t.code).toBe(2);
  expect(t.text).toContain("timeout after 1s");
  expect(argvOf(slow)).toContain(PRIMARY);
}, TIMEOUT);

test("AH-I007-S08:AC-3 judges nothing and gives one owner message on a stale or all-failing health line", () => {
  const dir = mkdtempSync(join(tmpdir(), "spec-judge-health-"));
  const line = (primary: string, fallback: string, hoursAgo: number) =>
    `2026 AH_SPEC_JUDGE_HEALTH {"primary":"${primary}","fallback":"${fallback}","at":"${new Date(Date.now() - hoursAgo * 3600_000).toISOString()}"}`;
  const check = (log: string) => {
    const file = join(dir, "log.txt");
    writeFileSync(file, log);
    const p = Bun.spawnSync(["bun", SCRIPT, "--health-check", file, "--model", PRIMARY, "--fallback-model", FALLBACK]);
    const out = p.stdout.toString().trim().split("\n");
    expect(out.length).toBe(1);
    return { code: p.exitCode, ...JSON.parse(out[0].slice("AH_SPEC_JUDGE_HEALTH_CHECK ".length)) };
  };
  // The newest line wins, whatever the order in the log.
  expect(check([line("pass", "pass", 1), line("fail", "fail", 3)].join("\n"))).toEqual({ code: 0, judge: true, model: PRIMARY });
  expect(check(line("fail", "pass", 1))).toEqual({ code: 0, judge: true, model: FALLBACK });
  for (const log of ["", line("pass", "pass", 25), line("fail", "fail", 1)]) {
    const r = check(log);
    expect(r.code).toBe(3);
    expect(r.judge).toBe(false);
    expect(r.message).toContain(PRIMARY);
    expect(r.message).toContain(FALLBACK);
  }
}, TIMEOUT);
