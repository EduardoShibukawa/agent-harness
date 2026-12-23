/**
 * Judge cascade (AH-I002-S08, AC-1 to AC-4), against a fake OpenAI-compatible server on a
 * loopback port. The real model runs only in the `Judge cascade live` workflow (BC-1).
 *
 * Run: bun test scripts/judge_cascade.test.ts   (part of mise run spec-check)
 */
import { afterAll, beforeAll, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { FREE_MODELS, MAX_CHUNK_LINES, chunkDiff, combine, parseArgs, type ChunkResult } from "./judge_cascade";

const TIMEOUT = 60_000;
const SCRIPT = join(fileURLToPath(new URL(".", import.meta.url)), "judge_cascade.ts");
/** A made-up key in the provider's shape, built at run time so no key literal sits in git. */
const KEY = ["nvapi", crypto.randomUUID().replaceAll("-", "")].join("-");

/** A file's diff with `n` added lines; `mark` goes on its first added line. */
function fileDiff(path: string, n: number, mark = ""): string {
  const head = [`diff --git a/${path} b/${path}`, "new file mode 100644", "--- /dev/null", `+++ b/${path}`, `@@ -0,0 +1,${n} @@`];
  return [...head, ...Array.from({ length: n }, (_, i) => `+const v${i} = ${i}; ${i === 0 ? mark : ""}`)].join("\n");
}

const seen: { auth: string[]; ps: string[] } = { auth: [], ps: [] };
let server: ReturnType<typeof Bun.serve>;
let base = "";

/** Answers by what the chunk holds: FAIL_ME fails, GARBLE_ME is not JSON, STATUS_401 is refused. */
beforeAll(() => {
  server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(req) {
      const auth = req.headers.get("authorization") ?? "";
      seen.auth.push(auth);
      seen.ps.push(Bun.spawnSync(["ps", "-axww", "-o", "args="]).stdout.toString());
      const text = (await req.json()).messages[0].content as string;
      if (text.includes("STATUS_401")) return new Response(`{"error":"bad key ${auth}"}`, { status: 401 });
      const section = text.split("diff --git ").find((s) => s.includes("FAIL_ME")) ?? "";
      const file = /^a\/\S+ b\/(\S+)/.exec(section)?.[1] ?? "";
      let content = '{"verdict":"pass","confidence":0.9,"reason":"fine","findings":[]}';
      if (text.includes("FAIL_ME")) content = `Thinking.\n{"verdict":"fail","confidence":0.8,"reason":"bad","findings":[{"file":"${file}","problem":"x"}]}`;
      if (text.includes("GARBLE_ME")) content = "verdict: maybe";
      if (text.includes("LOW_CONF")) content = '{"verdict":"pass","confidence":0.75,"reason":"ok","findings":[]}';
      return Response.json({ choices: [{ message: { content } }] });
    },
  });
  base = `http://127.0.0.1:${server.port}/v1`;
});
afterAll(() => server.stop(true));

/** Runs the adapter as a child process on a diff; returns its exit code, stdout and stderr. */
async function run(diff: string, extra: string[] = [], env: Record<string, string> = { OPENAI_API_KEY: KEY }) {
  const dir = mkdtempSync(join(tmpdir(), "jc-"));
  const input = join(dir, "input.json");
  writeFileSync(input, JSON.stringify({ diff }));
  const argv = ["bun", SCRIPT, "--base-url", base, ...extra, input];
  const p = Bun.spawn(argv, { env: { PATH: process.env.PATH ?? "", ...env }, stdout: "pipe", stderr: "pipe" });
  const [out, err, code] = await Promise.all([new Response(p.stdout).text(), new Response(p.stderr).text(), p.exited]);
  return { code, out, err, argv };
}

const result = (verdict: ChunkResult["verdict"], confidence: number, findings: string[] = []): ChunkResult => ({
  files: ["a"],
  verdict,
  confidence,
  reason: "",
  findings,
});

test("AH-I002-S08:AC-1 chunks never exceed 300 lines and lose no diff line", () => {
  const big = fileDiff("src/big.ts", 1000);
  const small = Array.from({ length: 40 }, (_, i) => fileDiff(`src/s${i}.ts`, 20 + (i % 7))).join("\n");
  for (const diff of [big, small, `${big}\n${small}`]) {
    const chunks = chunkDiff(diff);
    for (const c of chunks) expect(c.parts.reduce((n, p) => n + p.lines.length, 0)).toBeLessThanOrEqual(MAX_CHUNK_LINES);
    expect(chunks.flatMap((c) => c.parts.flatMap((p) => p.lines)).join("\n")).toBe(diff);
  }
  expect(chunkDiff(big).length).toBe(Math.ceil(1005 / MAX_CHUNK_LINES));
  expect(chunkDiff(small).length).toBeGreaterThan(1);
  expect(chunkDiff(small).every((c) => c.parts.every((p) => p.of === 1))).toBe(true);
});

test(
  "AH-I002-S08:AC-2 one failing chunk fails, one invalid chunk escalates, confidence is the minimum",
  async () => {
    expect(combine([result("pass", 0.9), result("fail", 0.8, ["b"]), result("escalate", 0)]).verdict).toBe("fail");
    expect(combine([result("pass", 0.9), result("escalate", 0)])).toEqual({ verdict: "escalate", confidence: 0, files: [] });
    expect(combine([])).toEqual({ verdict: "escalate", confidence: 0, files: [] });
    expect(combine([result("pass", 0.9), result("pass", 0.75)])).toEqual({ verdict: "pass", confidence: 0.75, files: [] });

    const clean = Array.from({ length: 4 }, (_, i) => fileDiff(`src/c${i}.ts`, 250)).join("\n");
    const pass = JSON.parse((await run(`${clean}\n${fileDiff("src/low.ts", 10, "LOW_CONF")}`)).out);
    expect(pass).toMatchObject({ verdict: "pass", confidence: 0.75, model: FREE_MODELS[0] });

    const failing = JSON.parse((await run(`${clean}\n${fileDiff("src/bad.ts", 30, "FAIL_ME")}\n${fileDiff("src/x.ts", 400, "GARBLE_ME")}`)).out);
    expect(failing.verdict).toBe("fail");
    expect(failing.files).toEqual(["src/bad.ts"]);
    expect(failing.confidence).toBe(0);

    const garbled = JSON.parse((await run(`${clean}\n${fileDiff("src/x.ts", 30, "GARBLE_ME")}`)).out);
    expect(garbled).toMatchObject({ verdict: "escalate", confidence: 0 });
    expect(garbled.reason).toContain("src/x.ts");
    expect(garbled.reason).toContain("finish_reason");
  },
  TIMEOUT,
);

test(
  "AH-I002-S08:AC-3 the key is in no argv, output or error message, also on a 401",
  async () => {
    seen.auth.length = 0;
    seen.ps.length = 0;
    const r = await run(fileDiff("src/a.ts", 20, "STATUS_401"));
    expect(r.code).toBe(0);
    expect(seen.auth).toEqual([`Bearer ${KEY}`]);
    const out = JSON.parse(r.out);
    expect(out.verdict).toBe("escalate");
    expect(out.reason).toContain("API answered 401");
    for (const text of [r.out, r.err, r.argv.join(" "), ...seen.ps]) expect(text).not.toContain(KEY);
    expect(seen.ps.join("\n")).toContain("judge_cascade.ts");
    expect(readFileSync(SCRIPT, "utf8")).not.toMatch(/child_process|Bun\.spawn|execSync/);

    const bad = await run(fileDiff("src/a.ts", 5), ["--timeout", "x"], { OPENAI_API_KEY: KEY });
    expect(bad.code).toBe(2);
    expect(`${bad.out}${bad.err}`).not.toContain(KEY);
  },
  TIMEOUT,
);

test(
  "AH-I002-S08:AC-4 the adapter starts only with a model in the free allowlist, which holds no paid model",
  async () => {
    for (const model of ["openai/gpt-5.4", "anthropic/claude-x", "", "nvidia/unknown-model"]) {
      const r = await run(fileDiff("src/a.ts", 5), ["--model", model]);
      expect(r.code).toBe(2);
      expect(r.out).toBe("");
      expect(r.err).toContain("free-model allowlist");
    }
    const ok = await run(fileDiff("src/a.ts", 5), ["--model", FREE_MODELS[1]]);
    expect(JSON.parse(ok.out)).toMatchObject({ verdict: "pass", model: FREE_MODELS[1] });
    for (const m of FREE_MODELS) {
      expect(m).toMatch(/^nvidia\//);
      expect(m).not.toMatch(/gpt|claude|gemini|openai|anthropic/);
    }
    expect(() => parseArgs(["--base-url", "https://api.openai.com/v1", "x"])).toThrow("base URL");
  },
  TIMEOUT,
);
