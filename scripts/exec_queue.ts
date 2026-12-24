/**
 * Executor queue (AH-I014-S01): which SPEC an agent may run, and the claim that lets one agent win.
 *
 *   bun scripts/exec_queue.ts next --agent <name>        SPECs that agent may claim, in order
 *   bun scripts/exec_queue.ts claim <id> --agent <name>  create spec/<id>; exit 3 when another holds it
 *   bun scripts/exec_queue.ts label --pr <n>             the PR's one exec:* label matches its SPEC
 *   bun scripts/exec_queue.ts smoke                      race the claim on a throwaway branch
 *
 * Other flags: --root <dir> (default `.`, an up-to-date checkout of main), --repo <owner/name>,
 * --mac-repo <owner/name>. Any API answer it does not expect is an error (exit 2), never "free".
 */
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { EXECUTORS, type SpecDoc, allSpecs, loadSpec, stateRules } from "./spec_check";
import { repoOf } from "./spec_evidence";

export const STALE_HOURS = 24;
export const DEFAULT_MAC_REPO = "EduardoShibukawa/llm-homelab";
/** Exit code of the agent that lost a claim. */
export const LOST = 3;

export interface Reply {
  status: number;
  body: any;
}
export type Api = (method: string, path: string, body?: object) => Promise<Reply>;

export interface Ctx {
  root: string;
  repo: string;
  macRepo: string;
  api: Api;
  now: () => number;
}

export const ghApi: Api = async (method, path, body) => {
  const args = ["gh", "api", "-X", method, path, ...(body ? ["--input", "-"] : [])];
  const p = Bun.spawn(args, { stdin: body ? new Blob([JSON.stringify(body)]) : "ignore", stdout: "pipe", stderr: "pipe" });
  const [out, err, code] = await Promise.all([new Response(p.stdout).text(), new Response(p.stderr).text(), p.exited]);
  if (code === 0) return { status: 200, body: out.trim() ? JSON.parse(out) : null };
  const status = Number(err.match(/HTTP (\d{3})/)?.[1] ?? 0);
  if (!status) throw new Error(`gh api ${method} ${path}: ${err.trim().slice(0, 200)}`);
  return { status, body: out.trim() || err.trim() };
};

async function get(ctx: Ctx, path: string): Promise<any> {
  const r = await ctx.api("GET", path);
  if (r.status !== 200) throw new Error(`GET ${path}: HTTP ${r.status}`);
  return r.body;
}

export const branchOf = (id: string): string => `spec/${id.toLowerCase()}`;

export function paused(root: string): boolean {
  const file = ["docs/intent.md", "docs/INTENT.md"].map((f) => join(root, f)).find((f) => existsSync(f));
  if (!file) throw new Error("no general intent (docs/intent.md) to read `pause` from");
  const front = readFileSync(file, "utf8").match(/^---\n([\s\S]*?)\n---\n/);
  return front !== null && (Bun.YAML.parse(front[1]) as any)?.pause === true;
}

function intentPriority(doc: SpecDoc): number {
  const file = join(dirname(doc.path), "INTENT.md");
  const m = existsSync(file) ? readFileSync(file, "utf8").match(/^priority:\s*(\d+)/m) : null;
  return m ? Number(m[1]) : 9;
}

/** Approved SPECs of this agent (or `any`) with dependencies done and state rules passing, in order. */
export function eligible(root: string, agent: string): SpecDoc[] {
  if (paused(root)) return [];
  const docs = allSpecs(root).map((rel) => loadSpec(root, rel));
  const done = new Set(docs.filter((d) => d.front.state === "done").map((d) => d.front.id));
  const key = (d: SpecDoc) => [intentPriority(d), Number(d.front.priority), String(new Date(d.front.approval?.at ?? 0).toISOString())];
  return docs
    .filter((d) => d.front.state === "approved" && (d.front.exec === agent || d.front.exec === "any"))
    .filter((d) => (d.front.depends_on ?? []).every((id: string) => done.has(id)) && stateRules(d).length === 0)
    .sort((a, b) => {
      const [x, y] = [key(a), key(b)];
      const i = x.findIndex((v, n) => v !== y[n]);
      return i < 0 ? 0 : x[i] < y[i] ? -1 : 1;
    });
}

/**
 * A claimed SPEC is free again only when nothing shows it is alive: no push for 24 hours, not
 * blocked, no check or Mac job queued or running, and no PR waiting for review.
 */
export async function isStale(ctx: Ctx, doc: { id: string; rel: string }): Promise<boolean> {
  const branch = branchOf(doc.id);
  const pushes = await get(ctx, `repos/${ctx.repo}/activity?ref=refs/heads/${branch}&per_page=1`);
  const last = Date.parse(pushes?.[0]?.timestamp ?? "");
  if (!Number.isFinite(last) || ctx.now() - last < STALE_HOURS * 3_600_000) return false;

  const file = await get(ctx, `repos/${ctx.repo}/contents/${doc.rel}?ref=${branch}`);
  const text = Buffer.from(file.content, "base64").toString();
  if (/^state:\s*blocked\b/m.test(text)) return false;

  const head = (await get(ctx, `repos/${ctx.repo}/git/ref/heads/${branch}`)).object.sha;
  const checks = await get(ctx, `repos/${ctx.repo}/commits/${head}/check-runs?per_page=100`);
  if (checks.check_runs.some((c: any) => c.status !== "completed")) return false;

  const name = new RegExp(`(^|[^a-z0-9])${doc.id.toLowerCase()}($|[^0-9])`);
  for (const status of ["queued", "in_progress", "waiting", "pending"]) {
    const runs = await get(ctx, `repos/${ctx.macRepo}/actions/runs?status=${status}&per_page=100`);
    if (runs.workflow_runs.some((r: any) => name.test(String(r.display_title).toLowerCase()))) return false;
  }

  const owner = ctx.repo.split("/")[0];
  const prs = await get(ctx, `repos/${ctx.repo}/pulls?state=open&head=${owner}:${branch}`);
  return !prs.some((p: any) => !p.draft);
}

async function refExists(ctx: Ctx, branch: string): Promise<boolean> {
  const r = await ctx.api("GET", `repos/${ctx.repo}/git/ref/heads/${branch}`);
  if (r.status !== 200 && r.status !== 404) throw new Error(`ref ${branch}: HTTP ${r.status}`);
  return r.status === 200;
}

export async function next(ctx: Ctx, agent: string): Promise<{ id: string; rel: string }[]> {
  const out: { id: string; rel: string }[] = [];
  for (const d of eligible(ctx.root, agent)) {
    const spec = { id: String(d.front.id), rel: relative(ctx.root, d.path) };
    if (!(await refExists(ctx, branchOf(spec.id))) || (await isStale(ctx, spec))) out.push(spec);
  }
  return out;
}

/** Creates the branch at the head of main; the create-ref API refuses an existing ref. */
export async function createClaim(ctx: Ctx, branch: string): Promise<number> {
  const main = (await get(ctx, `repos/${ctx.repo}/git/ref/heads/main`)).object.sha;
  const r = await ctx.api("POST", `repos/${ctx.repo}/git/refs`, { ref: `refs/heads/${branch}`, sha: main });
  if (r.status === 200 || r.status === 201) return 0;
  if (r.status === 422 && /already exists/i.test(JSON.stringify(r.body))) return LOST;
  throw new Error(`create ${branch}: HTTP ${r.status}`);
}

/**
 * Takes a stale branch over with an empty commit on `head`, never forced: whoever pushes second is
 * not a fast-forward and loses. The nonce keeps two takeovers from building the same commit.
 */
export async function takeOver(ctx: Ctx, branch: string, head: string, agent: string): Promise<number> {
  const tree = (await get(ctx, `repos/${ctx.repo}/git/commits/${head}`)).tree.sha;
  const message = `chore(intents): ${agent} takes over ${branch}\n\nClaim ${crypto.randomUUID()}`;
  const commit = await ctx.api("POST", `repos/${ctx.repo}/git/commits`, { message, tree, parents: [head] });
  if (commit.status !== 200 && commit.status !== 201) throw new Error(`takeover commit: HTTP ${commit.status}`);
  const r = await ctx.api("PATCH", `repos/${ctx.repo}/git/refs/heads/${branch}`, { sha: commit.body.sha, force: false });
  if (r.status === 200) return 0;
  if (r.status === 422) return LOST;
  throw new Error(`takeover ${branch}: HTTP ${r.status}`);
}

export async function claim(ctx: Ctx, id: string, agent: string): Promise<number> {
  const doc = eligible(ctx.root, agent).find((d) => d.front.id === id);
  if (!doc) throw new Error(`${id} is not an approved, unblocked SPEC of ${agent}`);
  const branch = branchOf(id);
  if ((await createClaim(ctx, branch)) === 0) return 0;
  const head = (await get(ctx, `repos/${ctx.repo}/git/ref/heads/${branch}`)).object.sha;
  if (!(await isStale(ctx, { id, rel: relative(ctx.root, doc.path) }))) return LOST;
  return takeOver(ctx, branch, head, agent);
}

/** Errors when the PR does not carry exactly the one executor label of its SPEC. */
export async function labelErrors(ctx: Ctx, pr: string): Promise<string[]> {
  const p = await get(ctx, `repos/${ctx.repo}/pulls/${pr}`);
  const ref = String(p.head.ref);
  const doc = allSpecs(ctx.root)
    .map((rel) => loadSpec(ctx.root, rel))
    .find((d) => ref === branchOf(String(d.front.id)) || ref.startsWith(`${branchOf(String(d.front.id))}-`));
  if (!doc) return [`no-spec-for-branch: ${ref}`];
  const labels: string[] = p.labels.map((l: any) => l.name).filter((n: string) => n.startsWith("exec:"));
  if (labels.length === 0) return ["label-missing"];
  if (labels.length > 1) return [`label-multiple: ${labels.join(", ")}`];
  const want = `exec:${doc.front.exec}`;
  return labels[0] === want ? [] : [`label-differs: ${labels[0]} is not ${want}`];
}

/** Real race of both claims on a throwaway branch, which is deleted whatever happens. */
export async function smoke(ctx: Ctx): Promise<{ claim: number[]; takeover: number[]; deleted: boolean }> {
  const branch = branchOf(`exec-queue-smoke-${crypto.randomUUID().slice(0, 8)}`);
  let claim: number[] = [];
  let takeover: number[] = [];
  let deleted = false;
  try {
    claim = (await Promise.all([createClaim(ctx, branch), createClaim(ctx, branch)])).sort();
    const head = (await get(ctx, `repos/${ctx.repo}/git/ref/heads/${branch}`)).object.sha;
    takeover = (await Promise.all([takeOver(ctx, branch, head, "smoke-a"), takeOver(ctx, branch, head, "smoke-b")])).sort();
  } finally {
    await ctx.api("DELETE", `repos/${ctx.repo}/git/refs/heads/${branch}`);
    deleted = !(await refExists(ctx, branch));
  }
  return { claim, takeover, deleted };
}

function flag(args: string[], name: string): string | undefined {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
}

export async function main(argv: string[], api: Api = ghApi, now: () => number = Date.now): Promise<number> {
  const emit = (tag: string, o: object) => console.log(`${tag} ${JSON.stringify(o)}`);
  try {
    const root = resolve(flag(argv, "--root") ?? ".");
    const repo = flag(argv, "--repo") ?? repoOf(root);
    if (!repo) throw new Error("no repository: pass --repo <owner/name>");
    const ctx: Ctx = { root, repo, macRepo: flag(argv, "--mac-repo") ?? DEFAULT_MAC_REPO, api, now };
    const [command, arg] = argv;
    if (command === "label") {
      const pr = flag(argv, "--pr") ?? "";
      if (!/^\d+$/.test(pr)) throw new Error("usage: label --pr <n>");
      const errors = await labelErrors(ctx, pr);
      emit("AH_EXEC_QUEUE_LABEL", { pr: Number(pr), errors });
      return errors.length ? 1 : 0;
    }
    if (command === "smoke") {
      const r = await smoke(ctx);
      emit("AH_EXEC_QUEUE_SMOKE", r);
      return r.deleted && `${r.claim}|${r.takeover}` === `0,${LOST}|0,${LOST}` ? 0 : 1;
    }
    let agent = flag(argv, "--agent") ?? "";
    if (agent === "pi") agent = "opencode"; // pi reads the opencode queue
    if (!EXECUTORS.includes(agent) || agent === "any") throw new Error("--agent must be duet, claude, opencode, antigravity or pi");
    if (command === "next") {
      emit("AH_EXEC_QUEUE_NEXT", { agent, specs: await next(ctx, agent) });
      return 0;
    }
    if (command === "claim" && arg && !arg.startsWith("--")) {
      const code = await claim(ctx, arg, agent);
      emit("AH_EXEC_QUEUE_CLAIM", { id: arg, agent, claimed: code === 0, branch: branchOf(arg) });
      return code;
    }
    throw new Error("usage: exec_queue.ts next|claim <id>|label --pr <n>|smoke");
  } catch (e) {
    emit("AH_EXEC_QUEUE_ERROR", { error: (e as Error).message });
    return 2;
  }
}

if (import.meta.main) process.exit(await main(process.argv.slice(2)));
