/**
 * `pr-artifacts` commit status (AH-I010-S01): turns "the PR has its artifacts" into a status the
 * merge rule can read, on the PR's current head SHA.
 *
 *   bun scripts/pr_artifacts_check.ts --repo <owner/name> --pr <n> [--dry-run] [--fixture <dir>]
 *
 * Reads the PR, its files, issue comments, artifacts (commit_oid=all) and commits through the REST
 * API (GITHUB_TOKEN), evaluates the rule and sets the `pr-artifacts` status on the head SHA.
 * `--dry-run` prints `AH_PR_ARTIFACTS {json}` and writes nothing. `--fixture <dir>` reads recorded
 * responses (pr.json, files.json, comments.json, artifacts.json, commits.json) instead of the
 * network. Any API error leaves the status untouched (never `success`) and exits 1.
 *
 * The rule (SPEC AH-I010-S01, "The rule"):
 *   R1 Intent                         a Claude PR that changes a SPEC or has a spec/* head branch
 *   R2 Verification                   head branch spec/*, pinned to a commit of the PR
 *   R3 Bench A-B (embedded_html)      label `bench`, pinned to a commit of the PR
 *   R4 Review, Fixes and decisions    every PR once a rubric comment for the head exists, pinned to it
 * Owner PRs (not Claude PRs): R1 to R3 do not apply; R4 applies once reviewed.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";

export interface Pr {
  number: number;
  body: string | null;
  head: { sha: string; ref: string };
  labels: { name: string }[];
}
export interface PrFile {
  filename: string;
}
export interface Comment {
  body: string | null;
}
export interface Artifact {
  name: string;
  type: string;
  commit_oid: string | null;
}
export interface Commit {
  sha: string;
  commit: { author: { name: string; email: string } | null; message: string };
}
export interface Result {
  state: "success" | "pending" | "failure";
  missing: string[];
  description: string;
}

export const CONTEXT = "pr-artifacts";
const CLAUDE_MARK = /Generated (with|by) \[Claude Code\]/;
const CLAUDE_AUTHOR = /^claude\b|noreply@anthropic\.com/i;
const CLAUDE_TRAILER = /^Co-Authored-By:\s*Claude\b/im;
const SPEC_PATH = /^intents\/.+\.spec\.md$|^docs\/(.+\/)?specs\//;
const RUBRIC_HEADER = /^#{1,3}\s*Review:\s*rubric v\d+/m;
const REVIEWED_SHA = /Reviewed SHA `([0-9a-f]{7,40})`/;

/** Opened by Claude: commits authored or co-authored by Claude and the Claude Code mark. */
export function isClaudePr(pr: Pr, commits: Commit[]): boolean {
  const byClaude = commits.some(
    (c) =>
      CLAUDE_AUTHOR.test(c.commit.author?.name ?? "") ||
      CLAUDE_AUTHOR.test(c.commit.author?.email ?? "") ||
      CLAUDE_TRAILER.test(c.commit.message),
  );
  return byClaude && CLAUDE_MARK.test(pr.body ?? "");
}

/** A rubric comment whose reviewed SHA is the head. */
export function reviewedHead(head: string, comments: Comment[]): boolean {
  return comments.some((c) => {
    const body = c.body ?? "";
    const sha = REVIEWED_SHA.exec(body)?.[1];
    return RUBRIC_HEADER.test(body) && sha !== undefined && head.startsWith(sha);
  });
}

export function evaluate(
  pr: Pr & { files?: PrFile[] },
  comments: Comment[],
  artifacts: Artifact[],
  commits: Commit[],
): Result {
  const head = pr.head.sha;
  const claude = isClaudePr(pr, commits);
  const specBranch = pr.head.ref.startsWith("spec/");
  const changesSpec = (pr.files ?? []).some((f) => SPEC_PATH.test(f.filename));
  const prShas = new Set(commits.map((c) => c.sha));
  const named = (n: string) => artifacts.filter((a) => a.name === n);
  const pinnedTo = (n: string, ok: (sha: string) => boolean, type?: string) =>
    named(n).some((a) => a.commit_oid !== null && ok(a.commit_oid) && (!type || a.type === type));
  const missing: string[] = [];

  if (claude && (changesSpec || specBranch) && named("Intent").length === 0) missing.push("Intent");
  const reviewed = reviewedHead(head, comments);
  if (reviewed) {
    if (claude && specBranch && !pinnedTo("Verification", (s) => prShas.has(s))) missing.push("Verification");
    const bench = pr.labels.some((l) => l.name === "bench");
    if (claude && bench && !pinnedTo("Bench A-B", (s) => prShas.has(s), "embedded_html")) missing.push("Bench A-B");
    for (const n of ["Review", "Fixes and decisions"]) if (!pinnedTo(n, (s) => s === head)) missing.push(n);
  }
  if (missing.length > 0) return { state: "failure", missing, description: `missing: ${missing.join(", ")}` };
  if (claude && !reviewed) return { state: "pending", missing, description: "waiting for review" };
  return { state: "success", missing, description: reviewed ? "all artifacts present" : "nothing applies yet" };
}

type Fetch = (path: string) => Promise<unknown>;

function api(repo: string, token: string): Fetch {
  const base = process.env.GITHUB_API_URL ?? "https://api.github.com";
  return async (path) => {
    const res = await fetch(`${base}/repos/${repo}/${path}`, {
      headers: { authorization: `Bearer ${token}`, accept: "application/vnd.github+json" },
    });
    if (!res.ok) throw new Error(`GET ${path}: HTTP ${res.status}`);
    return res.json();
  };
}

function fixture(dir: string): Fetch {
  const file = (path: string) =>
    path.includes("/files") ? "files" : path.includes("/comments") ? "comments"
      : path.includes("/artifacts") ? "artifacts" : path.includes("/commits") ? "commits" : "pr";
  return async (path) => JSON.parse(readFileSync(join(dir, `${file(path)}.json`), "utf8"));
}

async function pages<T>(get: Fetch, path: string): Promise<T[]> {
  const all: T[] = [];
  for (let page = 1; page <= 30; page++) {
    const sep = path.includes("?") ? "&" : "?";
    const batch = (await get(`${path}${sep}per_page=100&page=${page}`)) as T[];
    all.push(...batch);
    if (batch.length < 100) break;
  }
  return all;
}

export async function check(get: Fetch, n: number): Promise<{ sha: string; result: Result }> {
  const pr = (await get(`pulls/${n}`)) as Pr;
  const files = await pages<PrFile>(get, `pulls/${n}/files`);
  const comments = await pages<Comment>(get, `issues/${n}/comments`);
  const artifacts = await pages<Artifact>(get, `pulls/${n}/artifacts?commit_oid=all`);
  const commits = await pages<Commit>(get, `pulls/${n}/commits`);
  return { sha: pr.head.sha, result: evaluate({ ...pr, files }, comments, artifacts, commits) };
}

async function main(argv: string[]): Promise<number> {
  const arg = (k: string) => {
    const i = argv.indexOf(k);
    return i >= 0 ? argv[i + 1] : undefined;
  };
  const repo = arg("--repo");
  const n = Number(arg("--pr"));
  const dir = arg("--fixture");
  const dry = argv.includes("--dry-run") || dir !== undefined;
  const token = process.env.GITHUB_TOKEN ?? "";
  if (!repo || !Number.isInteger(n) || n <= 0 || (!dir && !token)) {
    console.error("usage: pr_artifacts_check.ts --repo <owner/name> --pr <n> [--dry-run] [--fixture <dir>] (GITHUB_TOKEN)");
    return 2;
  }
  const { sha, result } = await check(dir ? fixture(dir) : api(repo, token), n);
  console.log(`AH_PR_ARTIFACTS ${JSON.stringify({ pr: n, sha, ...result })}`);
  if (dry) return 0;
  const base = process.env.GITHUB_API_URL ?? "https://api.github.com";
  const res = await fetch(`${base}/repos/${repo}/statuses/${sha}`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, accept: "application/vnd.github+json" },
    body: JSON.stringify({ state: result.state, context: CONTEXT, description: result.description.slice(0, 140) }),
  });
  if (!res.ok) {
    console.error(`POST statuses/${sha}: HTTP ${res.status}`);
    return 1;
  }
  return 0;
}

if (import.meta.main) {
  main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (err) => {
      console.error(String(err));
      process.exit(1);
    },
  );
}
