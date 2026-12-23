/**
 * Publishing PR artifacts (AH-I007-S02, AC-1 to AC-3). A fake of the REST API records every
 * request; nothing talks to GitHub.
 *
 * Run: bun test scripts/pr_artifacts.test.ts
 */
import { expect, test } from "bun:test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { type Api, NAMES, type Response, main } from "./pr_artifacts";

const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const FIX = join(ROOT, "tests/fixtures/pr_artifacts/publish");
const TIMEOUT = 60_000;
const HEAD = "b".repeat(40);
const OLD = "a".repeat(40);
const OUT = "c".repeat(40);
const REPO = "EduardoShibukawa/agent-harness";

interface Call {
  method: string;
  path: string;
  body?: any;
}

/** A fake API for PR 7 (commits OLD and HEAD); `put` answers the writes in order, then 200. */
function fake(put: Response[] = []) {
  const calls: Call[] = [];
  const api: Api = async (method, path, body) => {
    calls.push({ method, path, body });
    const ok = (json: any): Response => ({ status: 200, headers: {}, json });
    if (method === "GET" && path === `repos/${REPO}/pulls/7`) return ok({ head: { sha: HEAD } });
    if (method === "GET" && path.startsWith(`repos/${REPO}/pulls/7/commits`)) return ok([{ sha: OLD }, { sha: HEAD }]);
    if (method === "GET" && path === "user") return ok({ login: "claude[bot]" });
    if (method === "PUT") return put.shift() ?? ok({ id: 41, name: decodeURIComponent(path.split("/").pop() ?? ""), commit_oid: body.commit_oid ?? null });
    return { status: 404, headers: {}, json: { message: "Not Found" } };
  };
  const waits: number[] = [];
  const sleep = async (ms: number) => {
    waits.push(ms);
  };
  return { api, calls, sleep, waits };
}

const publish = (f: ReturnType<typeof fake>, name: string, file: string, sha: string | null = HEAD) =>
  main(["publish", "--repo", REPO, "--pr", "7", ...(sha ? ["--sha", sha] : []), "--name", name, "--file", file], f.api, f.sleep);
const puts = (f: ReturnType<typeof fake>) => f.calls.filter((c) => c.method === "PUT");
const md = join(FIX, "verification.md");

test("AH-I007-S02:AC-1 publish sends the documented request for each name, without commit_oid only for Intent", async () => {
  for (const name of NAMES) {
    const f = fake();
    const file = name === "Bench A-B" ? join(FIX, "bench.html") : md;
    expect(await publish(f, name, file, name === "Intent" ? null : HEAD)).toBe(0);
    const [put] = puts(f);
    expect(puts(f).length).toBe(1);
    expect(put.path).toBe(`repos/${REPO}/pulls/7/artifacts/${encodeURIComponent(name)}`);
    expect(put.body.type).toBe(name === "Bench A-B" ? "embedded_html" : "generic");
    if (name === "Intent") expect("commit_oid" in put.body).toBe(false);
    else expect(put.body.commit_oid).toBe(HEAD);
    expect(put.body.body).toStartWith(name === "Bench A-B" ? "<section" : "# Verification: fixture");
  }
  // Every name but Intent needs a full SHA; nothing is sent without one.
  const f = fake();
  expect(await publish(f, "Review", md, null)).toBe(1);
  expect(f.calls).toEqual([]);
}, TIMEOUT);

test("AH-I007-S02:AC-2 publish refuses planted files and a SHA outside the PR, with no write", async () => {
  const dir = mkdtempSync(join(tmpdir(), "pr-artifacts-"));
  const ip = ["192", "168", "7", "20"].join(".");
  const home = ["", "Users", "alice", "logs"].join("/");
  const planted: Record<string, string> = {
    // Built at runtime: a literal tag here would trip the repo's own UI-layer check.
    "script.html": `<p>ok</p>${["<", "script>"].join("")}fetch('x')${["</", "script>"].join("")}`,
    "external.html": '<img src="https://example.com/pixel.png">',
    "home.md": `# Verification\n\nLogs in ${home}.\n`,
    "leak.md": `# Verification\n\nThe bench host is ${ip}.\n`,
  };
  for (const [name, text] of Object.entries(planted)) {
    writeFileSync(join(dir, name), text);
    const f = fake();
    expect(await publish(f, "Verification", join(dir, name))).toBe(1);
    expect(f.calls).toEqual([]);
  }
  const f = fake();
  expect(await publish(f, "Review", md, OUT)).toBe(1);
  expect(puts(f)).toEqual([]);
}, TIMEOUT);

test("AH-I007-S02:AC-3 a non-head SHA gets the History line; 429 waits the server's delay and stops after three tries", async () => {
  const old = fake();
  expect(await publish(old, "Review", md, OLD)).toBe(0);
  expect(puts(old)[0].body.body).toStartWith(`History: reviewed ${OLD}, head is ${HEAD}\n\n# Verification`);
  expect(puts(old)[0].body.commit_oid).toBe(OLD);
  const html = fake();
  expect(await publish(html, "Bench A-B", join(FIX, "bench.html"), OLD)).toBe(0);
  expect(puts(html)[0].body.body).toStartWith(`<p>History: reviewed ${OLD}, head is ${HEAD}</p>\n<section`);

  const busy: Response = { status: 429, headers: { "retry-after": "7" }, json: { message: "rate limited" } };
  const once = fake([busy]);
  expect(await publish(once, "Review", md)).toBe(0);
  expect(puts(once).length).toBe(2);
  expect(once.waits).toEqual([7000]);

  const down = fake([busy, { status: 502, headers: { "retry-after": "3" }, json: null }, busy, busy]);
  expect(await publish(down, "Review", md)).toBe(1);
  expect(puts(down).length).toBe(3);
  expect(down.waits).toEqual([7000, 3000]);
}, TIMEOUT);

test("AH-I007-S02:whoami prints the login the token acts as", async () => {
  const f = fake();
  const lines: string[] = [];
  const log = console.log;
  console.log = (s: string) => lines.push(s);
  try {
    expect(await main(["whoami"], f.api, f.sleep)).toBe(0);
  } finally {
    console.log = log;
  }
  expect(lines).toEqual(["claude[bot]"]);
});
