// Tests for the `pr-artifacts` status (AH-I010-S01). Fixtures only; the CLI test talks to a
// local fake of the REST API, never to GitHub.
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { type Artifact, type Comment, type Commit, evaluate, type Pr } from "./pr_artifacts_check";

const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const FIX = join(ROOT, "tests", "fixtures", "pr_artifacts");
const TIMEOUT = 60_000;
const HEAD = "b".repeat(40);
const OLD = "a".repeat(40);
const MARK = "\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)";
const claudeCommits: Commit[] = [
  { sha: OLD, commit: { author: { name: "Claude", email: "noreply@anthropic.com" }, message: "feat: x" } },
  { sha: HEAD, commit: { author: { name: "Claude", email: "noreply@anthropic.com" }, message: "fix: y" } },
];
const ownerCommits: Commit[] = [
  { sha: HEAD, commit: { author: { name: "Owner", email: "owner@example.com" }, message: "docs: z" } },
];
const rubric = (sha: string): Comment => ({ body: `## Review: rubric v3: Ready\n\nReviewed SHA \`${sha.slice(0, 7)}\`` });
const art = (name: string, commit_oid: string | null, type = "generic"): Artifact => ({ name, type, commit_oid });
const reviewArts = (sha = HEAD) => [art("Review", sha), art("Fixes and decisions", sha)];

function pr(over: { ref?: string; body?: string; labels?: string[]; files?: string[] } = {}) {
  const p: Pr & { files: { filename: string }[] } = {
    number: 7,
    body: over.body ?? `## Intent\nx${MARK}`,
    head: { sha: HEAD, ref: over.ref ?? "claude/topic" },
    labels: (over.labels ?? []).map((name) => ({ name })),
    files: (over.files ?? ["scripts/a.ts"]).map((filename) => ({ filename })),
  };
  return p;
}

test("AH-I010-S01:AC-1 a Claude PR that changes a SPEC without Intent fails", () => {
  const spec = pr({ files: ["intents/2026-12-22-x/S01-y.spec.md"] });
  expect(evaluate(spec, [], [], claudeCommits)).toEqual({
    state: "failure",
    missing: ["Intent"],
    description: "missing: Intent",
  });
  const h80 = pr({ files: ["docs/apps/hkit/specs/SPEC-H99-x.md"] });
  expect(evaluate(h80, [], [], claudeCommits).missing).toEqual(["Intent"]);
  const branch = pr({ ref: "spec/ah-i010-s01" });
  expect(evaluate(branch, [], [], claudeCommits).missing).toEqual(["Intent"]);
});

test("AH-I010-S01:AC-1 with Intent and no rubric comment for the head it is pending", () => {
  const p = pr({ ref: "spec/ah-i010-s01" });
  const r = evaluate(p, [rubric(OLD)], [art("Intent", null)], claudeCommits);
  expect(r).toEqual({ state: "pending", missing: [], description: "waiting for review" });
});

test("AH-I010-S01:AC-1 a reviewed head with Review pinned to an older commit fails", () => {
  const arts = [art("Review", OLD), art("Fixes and decisions", HEAD)];
  const r = evaluate(pr(), [rubric(HEAD)], arts, claudeCommits);
  expect(r.state).toBe("failure");
  expect(r.missing).toEqual(["Review"]);
});

test("AH-I010-S01:AC-1 a reviewed spec/* PR without Verification fails", () => {
  const p = pr({ ref: "spec/ah-i010-s01" });
  const base = [art("Intent", null), ...reviewArts()];
  expect(evaluate(p, [rubric(HEAD)], base, claudeCommits).missing).toEqual(["Verification"]);
  const pinned = [...base, art("Verification", OLD)];
  expect(evaluate(p, [rubric(HEAD)], pinned, claudeCommits).state).toBe("success");
  const foreign = [...base, art("Verification", "c".repeat(40))];
  expect(evaluate(p, [rubric(HEAD)], foreign, claudeCommits).missing).toEqual(["Verification"]);
});

test("AH-I010-S01:AC-1 the bench label needs an embedded_html Bench A-B", () => {
  const p = pr({ labels: ["bench"] });
  const generic = [...reviewArts(), art("Bench A-B", HEAD)];
  expect(evaluate(p, [rubric(HEAD)], generic, claudeCommits).missing).toEqual(["Bench A-B"]);
  const page = [...reviewArts(), art("Bench A-B", OLD, "embedded_html")];
  expect(evaluate(p, [rubric(HEAD)], page, claudeCommits).state).toBe("success");
});

test("AH-I010-S01:AC-1 owner PRs: success before review, R4 only after", () => {
  const owner = pr({ body: "Owner's change", ref: "spec/x", files: ["intents/a/S01-b.spec.md"] });
  expect(evaluate(owner, [], [], ownerCommits)).toEqual({
    state: "success",
    missing: [],
    description: "nothing applies yet",
  });
  expect(evaluate(owner, [rubric(HEAD)], [], ownerCommits).missing).toEqual(["Review", "Fixes and decisions"]);
  expect(evaluate(owner, [rubric(HEAD)], reviewArts(), ownerCommits).state).toBe("success");
  // Claude commits without the mark in the body are not a Claude PR.
  expect(evaluate(owner, [], [], claudeCommits).state).toBe("success");
});

test("AH-I010-S01:AC-1 recorded PRs: #114 lacks Intent, #111 has everything", () => {
  const load = (n: number, f: string) => JSON.parse(readFileSync(join(FIX, `pr${n}`, `${f}.json`), "utf8"));
  const run = (n: number) =>
    evaluate({ ...load(n, "pr"), files: load(n, "files") }, load(n, "comments"), load(n, "artifacts"), load(n, "commits"));
  expect(run(114)).toEqual({ state: "failure", missing: ["Intent"], description: "missing: Intent" });
  expect(run(111)).toEqual({ state: "success", missing: [], description: "all artifacts present" });
});

/** A local fake of the REST API that serves a recorded PR and records every request. */
function fakeApi(n: number) {
  const seen: { method: string; path: string; body: string }[] = [];
  const dir = join(FIX, `pr${n}`);
  const server = Bun.serve({
    port: 0,
    async fetch(req) {
      const path = new URL(req.url).pathname;
      seen.push({ method: req.method, path, body: await req.text() });
      if (req.method === "POST") return Response.json({}, { status: 201 });
      const name = path.endsWith("/files") ? "files" : path.endsWith("/comments") ? "comments"
        : path.endsWith("/artifacts") ? "artifacts" : path.endsWith("/commits") ? "commits" : "pr";
      return new Response(readFileSync(join(dir, `${name}.json`)), { headers: { "content-type": "application/json" } });
    },
  });
  return { server, seen, url: `http://127.0.0.1:${server.port}` };
}

async function cli(url: string, extra: string[]) {
  const proc = Bun.spawn(["bun", join(ROOT, "scripts", "pr_artifacts_check.ts"), "--repo", "o/r", "--pr", "114", ...extra], {
    env: { ...process.env, GITHUB_API_URL: url, GITHUB_TOKEN: "test-token" },
    stdout: "pipe",
    stderr: "pipe",
  });
  const out = await new Response(proc.stdout).text();
  return { code: await proc.exited, out };
}

test("AH-I010-S01:AC-2 --dry-run on recorded responses prints evaluate's result and writes nothing", async () => {
  const api = fakeApi(114);
  try {
    const dry = await cli(api.url, ["--dry-run"]);
    expect(dry.code).toBe(0);
    const line = dry.out.split("\n").find((l) => l.startsWith("AH_PR_ARTIFACTS "));
    const printed = JSON.parse((line ?? "").slice("AH_PR_ARTIFACTS ".length));
    expect(printed).toEqual({
      pr: 114,
      sha: "afc3818bb7173de319bec19a831a76138676cb15",
      state: "failure",
      missing: ["Intent"],
      description: "missing: Intent",
    });
    expect(api.seen.every((r) => r.method === "GET")).toBe(true);
    expect(api.seen.some((r) => r.path.endsWith("/artifacts"))).toBe(true);
    // Without --dry-run the same run sets exactly one status, on the head SHA.
    const live = await cli(api.url, []);
    expect(live.code).toBe(0);
    const posts = api.seen.filter((r) => r.method === "POST");
    expect(posts.map((p) => p.path)).toEqual(["/repos/o/r/statuses/afc3818bb7173de319bec19a831a76138676cb15"]);
    expect(JSON.parse(posts[0].body)).toEqual({ state: "failure", context: "pr-artifacts", description: "missing: Intent" });
  } finally {
    api.server.stop(true);
  }
}, TIMEOUT);

test("AH-I010-S01:AC-3 the workflow only reads PRs, writes statuses and never checks out the PR head", () => {
  const text = readFileSync(join(ROOT, ".github", "workflows", "pr-artifacts.yml"), "utf8");
  const wf = Bun.YAML.parse(text) as Record<string, any>;
  expect(wf.permissions).toEqual({ "pull-requests": "read", statuses: "write" });
  expect(Object.keys(wf.on).sort()).toEqual(["issue_comment", "pull_request", "workflow_dispatch"]);
  expect(text).not.toContain("pull_request_target");
  expect(text).not.toMatch(/github\.event\.pull_request\.head|github\.head_ref|refs\/pull/);
  const steps = Object.values(wf.jobs as Record<string, any>).flatMap((j) => j.steps ?? []);
  const checkouts = steps.filter((s) => String(s.uses ?? "").startsWith("actions/checkout@"));
  expect(checkouts.length).toBe(1);
  expect(checkouts[0].with).toMatchObject({ repository: "EduardoShibukawa/agent-harness", ref: "main" });
});
