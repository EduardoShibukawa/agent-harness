/**
 * Publish one PR artifact (SPEC-H80 §4, AH-I007-S02). Repo-agnostic: every reviewer and executor
 * calls this instead of its own REST call, so each name gets the same request every time.
 *
 *   bun scripts/pr_artifacts.ts publish --repo <owner/name> --pr <n> --sha <sha> --name <name> --file <path> [--root <dir>]
 *   bun scripts/pr_artifacts.ts whoami
 *
 * `publish` refuses, before any request, a file with a script tag, an external src/href, a home
 * path or a gitleaks finding (the rules of `--root`, default this checkout). It then reads the PR:
 * a SHA that is not one of its commits is refused with no write; a SHA that is not the head gets a
 * first line "History: reviewed <sha>, head is <head>". `429` and `5xx` are retried with the
 * server's delay, three tries in all. Requests go through `gh api`, which carries the caller's
 * token. `whoami` prints the login that token acts as, so a caller can stop before a second
 * identity creates a duplicate artifact (SPEC-H80 §4.2.2).
 */
import { readFileSync } from "node:fs";
import { basename, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { type SpecDoc, leakRules } from "./spec_check";

export const NAMES = ["Intent", "Verification", "Review", "Fixes and decisions", "Bench A-B"] as const;
export const TRIES = 3;
const REPO_ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..");

export interface Response {
  status: number;
  headers: Record<string, string>;
  json: any;
}
/** One REST call; `body` is sent as JSON. */
export type Api = (method: string, path: string, body?: unknown) => Promise<Response>;
export type Sleep = (ms: number) => Promise<void>;

export interface PublishArgs {
  repo: string;
  pr: number;
  sha: string | null;
  name: string;
  file: string;
  root?: string;
}

export class Refused extends Error {}

/** Problems in the file itself; none of them needs a request. */
export function contentRules(text: string, file: string, root: string): string[] {
  const errors: string[] = [];
  if (/<script\b/i.test(text)) errors.push("script-tag");
  const ext = text.match(/\b(?:src|href)\s*=\s*["']?\s*(?:https?:)?\/\/[^\s"'>]+/i);
  if (ext) errors.push(`external-source: ${ext[0]}`);
  const home = text.match(/\/(?:Users|home)\/[A-Za-z][\w.-]*/);
  if (home) errors.push(`home-path: ${home[0]}`);
  errors.push(...leakRules(root, { path: file, draftPath: null } as SpecDoc));
  return errors;
}

/** The artifact request for one name (SPEC-H80 §4.2.1): `type` on every write, `commit_oid` for all but Intent. */
export function request(name: string, file: string, body: string, sha: string | null): Record<string, unknown> {
  const type = name === "Bench A-B" || /\.html?$/i.test(extname(file)) ? "embedded_html" : "generic";
  return name === "Intent" ? { body, type } : { body, type, commit_oid: sha };
}

function delayMs(r: Response, attempt: number): number {
  const after = Number(r.headers["retry-after"]);
  if (Number.isFinite(after) && after >= 0) return after * 1000;
  const reset = Number(r.headers["x-ratelimit-reset"]);
  if (Number.isFinite(reset) && reset > 0) return Math.max(0, reset * 1000 - Date.now());
  return 2 ** attempt * 1000;
}

/** One call with the retry rule: 429 and 5xx wait the server's delay; three tries in all. */
export async function call(api: Api, sleep: Sleep, method: string, path: string, body?: unknown): Promise<Response> {
  for (let attempt = 1; ; attempt++) {
    const r = await api(method, path, body);
    const retry = r.status === 429 || r.status >= 500;
    if (!retry) {
      if (r.status >= 400) throw new Error(`${method} ${path}: HTTP ${r.status} ${JSON.stringify(r.json?.message ?? "")}`);
      return r;
    }
    if (attempt >= TRIES) throw new Error(`${method} ${path}: HTTP ${r.status} after ${TRIES} tries`);
    await sleep(delayMs(r, attempt));
  }
}

/** Every commit SHA of the PR (paged). */
async function prCommits(api: Api, sleep: Sleep, repo: string, pr: number): Promise<string[]> {
  const shas: string[] = [];
  for (let page = 1; ; page++) {
    const r = await call(api, sleep, "GET", `repos/${repo}/pulls/${pr}/commits?per_page=100&page=${page}`);
    const batch = (r.json as { sha: string }[]).map((c) => c.sha);
    shas.push(...batch);
    if (batch.length < 100) return shas;
  }
}

/** Publish one artifact; returns the API's answer. Throws Refused before any write on a bad input. */
export async function publish(api: Api, sleep: Sleep, a: PublishArgs): Promise<any> {
  if (!(NAMES as readonly string[]).includes(a.name)) throw new Refused(`unknown name: ${a.name} (one of ${NAMES.join(", ")})`);
  if (!/^[\w.-]+\/[\w.-]+$/.test(a.repo)) throw new Refused(`bad repo: ${a.repo}`);
  if (a.name !== "Intent" && !/^[0-9a-f]{40}$/.test(a.sha ?? "")) throw new Refused(`${a.name} needs --sha, a full commit SHA`);
  let text = readFileSync(a.file, "utf8");
  const bad = contentRules(text, a.file, a.root ?? REPO_ROOT);
  if (bad.length) throw new Refused(`refused ${basename(a.file)}: ${bad.join("; ")}`);
  if (a.name !== "Intent") {
    const head = (await call(api, sleep, "GET", `repos/${a.repo}/pulls/${a.pr}`)).json.head.sha as string;
    if (!(await prCommits(api, sleep, a.repo, a.pr)).includes(a.sha as string)) throw new Refused(`${a.sha} is not a commit of PR #${a.pr}`);
    if (a.sha !== head) {
      const line = `History: reviewed ${a.sha}, head is ${head}`;
      text = request(a.name, a.file, "", null).type === "embedded_html" ? `<p>${line}</p>\n${text}` : `${line}\n\n${text}`;
    }
  }
  const path = `repos/${a.repo}/pulls/${a.pr}/artifacts/${encodeURIComponent(a.name)}`;
  return (await call(api, sleep, "PUT", path, request(a.name, a.file, text, a.sha))).json;
}

export async function whoami(api: Api, sleep: Sleep): Promise<string> {
  return (await call(api, sleep, "GET", "user")).json.login;
}

/** The real transport: `gh api --include`, so the status and headers come back with the body. */
export const ghApi: Api = async (method, path, body) => {
  const args = ["gh", "api", "--include", "-X", method, path, ...(body === undefined ? [] : ["--input", "-"])];
  const p = Bun.spawnSync(args, { stdin: body === undefined ? "ignore" : Buffer.from(JSON.stringify(body)), stdout: "pipe", stderr: "pipe" });
  const out = p.stdout.toString();
  const status = Number(out.match(/^HTTP\/[\d.]+ (\d{3})/)?.[1]);
  if (!status) throw new Error(`gh api ${method} ${path}: ${p.stderr.toString().trim() || "no response"}`);
  const split = out.search(/\r?\n\r?\n/);
  const headers: Record<string, string> = {};
  for (const l of out.slice(0, split).split(/\r?\n/).slice(1)) {
    const i = l.indexOf(":");
    if (i > 0) headers[l.slice(0, i).trim().toLowerCase()] = l.slice(i + 1).trim();
  }
  const raw = out.slice(split).trim();
  let json: unknown = null;
  try {
    json = raw ? JSON.parse(raw) : null;
  } catch {
    json = { message: raw.slice(0, 200) };
  }
  return { status, headers, json };
};

const realSleep: Sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function flag(argv: string[], name: string): string | undefined {
  const i = argv.indexOf(name);
  return i >= 0 ? argv[i + 1] : undefined;
}

export async function main(argv: string[], api: Api = ghApi, sleep: Sleep = realSleep): Promise<number> {
  try {
    if (argv[0] === "whoami") {
      console.log(await whoami(api, sleep));
      return 0;
    }
    if (argv[0] === "publish") {
      const [repo, pr, name, file] = ["--repo", "--pr", "--name", "--file"].map((f) => flag(argv, f));
      if (!repo || !pr || !name || !file || !/^\d+$/.test(pr)) throw new Refused("publish needs --repo, --pr <n>, --name and --file");
      const root = flag(argv, "--root");
      const out = await publish(api, sleep, { repo, pr: Number(pr), sha: flag(argv, "--sha") ?? null, name, file, root: root ? resolve(root) : undefined });
      console.log(`AH_PR_ARTIFACT ${JSON.stringify({ repo, pr: Number(pr), name, id: out?.id ?? null, commit_oid: out?.commit_oid ?? null })}`);
      return 0;
    }
    console.error("usage: pr_artifacts.ts publish --repo <owner/name> --pr <n> [--sha <sha>] --name <name> --file <path> [--root <dir>] | whoami");
    return 2;
  } catch (e) {
    console.error(`pr_artifacts: ${(e as Error).message}`);
    return 1;
  }
}

if (import.meta.main) process.exit(await main(process.argv.slice(2)));
