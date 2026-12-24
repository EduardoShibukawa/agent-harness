/**
 * Executor queue (AH-I014-S01, AC-2 to AC-4): a fixture repo in a private temp dir and a fake API.
 * The real race runs with `exec_queue.ts smoke` (BC-1).
 *
 * Run: bun test scripts/exec_queue.test.ts   (part of mise run spec-check)
 */
import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { type Api, type Ctx, claim, labelErrors, next } from "./exec_queue";
import { EXECUTORS, specHash } from "./spec_check";

const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const FIX = join(ROOT, "tests/fixtures/intents");
const NOW = Date.parse("2026-12-30T00:00:00Z");
const HOUR = 3_600_000;

/** A repo with one approved SPEC per executor value, ids AH-I900-S01 to S05. */
function fixture(pause = false): string {
  const root = mkdtempSync(join(tmpdir(), "exec-queue-"));
  mkdirSync(join(root, "docs"));
  writeFileSync(join(root, "docs/intent.md"), `---\npause: ${pause}\n---\n`);
  const dir = join(root, "intents/x");
  mkdirSync(dir, { recursive: true });
  EXECUTORS.forEach((exec, i) => {
    const draft = join(dir, `S0${i + 1}.draft.md`);
    writeFileSync(draft, readFileSync(join(FIX, "good.draft.md"), "utf8"));
    const file = join(dir, `S0${i + 1}.spec.md`);
    const text = readFileSync(join(FIX, "good.spec.md"), "utf8")
      .replace("id: AH-I900-S01", `id: AH-I900-S0${i + 1}`)
      .replace("draft: good.draft.md", `draft: S0${i + 1}.draft.md`)
      .replace("state: judging", "state: approved")
      .replace("exec: duet", `exec: ${exec}`);
    writeFileSync(file, text);
    const hash = specHash(file, draft);
    writeFileSync(
      file,
      text
        .replace("  verdict: null", "  verdict: ready")
        .replace(/(judge:[\s\S]*?)spec_hash: null/, `$1spec_hash: ${hash}`)
        .replace(/^ {2}spec_hash: null/m, `  spec_hash: ${hash}`),
    );
  });
  return root;
}

interface Branch {
  pushedAgo?: number;
  state?: string;
  check?: string;
  macTitle?: string;
  draft?: boolean;
}

/** Fake GitHub with the given `spec/<id>` branches. */
function github(branches: Record<string, Branch> = {}, labels: string[] = [], head = "spec/ah-i900-s02"): Api {
  return async (method, path) => {
    const ok = (body: unknown) => ({ status: 200, body });
    const name = path.match(/spec\/ah-i900-s0\d/)?.[0] ?? "";
    const b = branches[name];
    if (method === "POST" && path.endsWith("/git/refs")) return { status: 422, body: "Reference already exists" };
    if (method === "POST") return { status: 201, body: { sha: "new" } };
    if (method === "PATCH") return ok({});
    if (/\/pulls\/\d+$/.test(path)) return ok({ head: { ref: head }, labels: labels.map((n) => ({ name: n })) });
    if (path.includes("/git/ref/heads/main")) return ok({ object: { sha: "m" } });
    if (path.includes("/git/ref/")) return b ? ok({ object: { sha: name } }) : { status: 404, body: "" };
    if (path.includes("/git/commits/")) return ok({ tree: { sha: "t" } });
    if (path.includes("/activity?")) return ok([{ timestamp: new Date(NOW - (b?.pushedAgo ?? 0) * HOUR).toISOString() }]);
    if (path.includes("/contents/")) return ok({ content: Buffer.from(`state: ${b?.state ?? "running"}\n`).toString("base64") });
    if (path.includes("/check-runs")) {
      const of = Object.entries(branches).find(([n]) => path.includes(n))?.[1];
      return ok({ check_runs: of?.check ? [{ status: of.check }] : [] });
    }
    if (path.includes("/actions/runs?")) {
      const titles = Object.values(branches).flatMap((x) => (x.macTitle && path.includes("in_progress") ? [{ display_title: x.macTitle }] : []));
      return ok({ workflow_runs: titles });
    }
    if (path.includes("/pulls?")) return ok(b?.draft === undefined ? [] : [{ draft: b.draft }]);
    throw new Error(`unexpected ${method} ${path}`);
  };
}

const ctx = (root: string, api: Api): Ctx => ({ root, api, repo: "o/r", macRepo: "o/mac", now: () => NOW });
const ids = async (c: Ctx, agent: string) => (await next(c, agent)).map((s) => s.id);

test("AH-I014-S01:AC-2 label passes on one matching label and fails on none, two or a different one", async () => {
  const root = fixture();
  const check = (labels: string[], head?: string) => labelErrors(ctx(root, github({}, labels, head)), "7");
  expect(await check(["exec:claude", "bug"])).toEqual([]);
  expect(await check(["exec:claude"], "spec/ah-i900-s02-done")).toEqual([]);
  expect(await check(["bug"])).toEqual(["label-missing"]);
  expect(await check(["exec:claude", "exec:duet"])).toEqual(["label-multiple: exec:claude, exec:duet"]);
  expect(await check(["exec:duet"])).toEqual(["label-differs: exec:duet is not exec:claude"]);
  expect(await check(["exec:claude"], "feature/x")).toEqual(["no-spec-for-branch: feature/x"]);
});

test("AH-I014-S01:AC-3 next gives each agent its own SPECs and the `any` ones, and none when paused", async () => {
  const c = ctx(fixture(), github());
  expect(await ids(c, "duet")).toEqual(["AH-I900-S01", "AH-I900-S05"]);
  expect(await ids(c, "claude")).toEqual(["AH-I900-S02", "AH-I900-S05"]);
  expect(await ids(c, "opencode")).toEqual(["AH-I900-S03", "AH-I900-S05"]);
  expect(await ids(c, "antigravity")).toEqual(["AH-I900-S04", "AH-I900-S05"]);
  const stopped = ctx(fixture(true), github());
  for (const agent of EXECUTORS) expect(await ids(stopped, agent)).toEqual([]);
});

test("AH-I014-S01:AC-4 a claimed SPEC is free again after 24 hours, unless blocked, in a gate or in review", async () => {
  const root = fixture();
  const offered = async (b: Branch) => (await ids(ctx(root, github({ "spec/ah-i900-s01": b })), "duet")).includes("AH-I900-S01");
  expect(await offered({ pushedAgo: 24 })).toBe(true);
  expect(await offered({ pushedAgo: 30, draft: true })).toBe(true);
  expect(await offered({ pushedAgo: 23.9 })).toBe(false);
  expect(await offered({ pushedAgo: 30, state: "blocked" })).toBe(false);
  expect(await offered({ pushedAgo: 30, check: "in_progress" })).toBe(false);
  expect(await offered({ pushedAgo: 30, macTitle: "bench (ah-i900-s01)" })).toBe(false);
  expect(await offered({ pushedAgo: 30, draft: false })).toBe(false);
  // claim refuses a live branch and takes a stale one over.
  const at = (pushedAgo: number) => claim(ctx(root, github({ "spec/ah-i900-s01": { pushedAgo } })), "AH-I900-S01", "duet");
  expect(await at(1)).toBe(3);
  expect(await at(25)).toBe(0);
});
