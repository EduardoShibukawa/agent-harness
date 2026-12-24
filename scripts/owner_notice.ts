/**
 * Notice that calls the owner to a blocked PR (AH-I014-S03).
 *
 *   bun scripts/owner_notice.ts post --pr <n>              comment the PR's `## Blocked` questions once
 *   bun scripts/owner_notice.ts withdraw --pr <n> | --all  edit live notices so they ask for nothing
 *
 * Other flag: --repo <owner/name>. The PR body is data: read through the API, never executed.
 * `post` exits 1 when a question is malformed, `withdraw` when a notice is still live; an API
 * answer neither expects is an error (exit 2).
 */
import { createHash } from "node:crypto";
import { type Api, ghApi } from "./exec_queue";
import { repoOf } from "./spec_evidence";

export const BOT = "github-actions[bot]";
const WITHDRAWN_MARK = "<!-- ah-owner-notice-withdrawn -->";
const WITHDRAWN_TEXT =
  "Withdrawn: this notice no longer needs an answer here. The questions stay in the PR body; answer them in the chat.";

interface Comment {
  id: number;
  body: string;
  user: { login: string; type: string } | null;
}

export interface Notice {
  id: number;
  key: string;
  live: boolean;
}

/** Lines with whether each sits in a code fence, where a heading or a number is only text. */
function fenced(text: string): { line: string; code: boolean }[] {
  let fence = "";
  return text.split("\n").map((line) => {
    const mark = line.match(/^ {0,3}(`{3,}|~{3,})/)?.[1];
    if (!fence && mark) fence = mark;
    else if (fence && mark?.startsWith(fence) && line.trim() === mark) fence = "";
    else return { line, code: fence !== "" };
    return { line, code: true };
  });
}

/** The visible text of the `## Blocked` section; null when the PR is not blocked. */
export function blockedSection(body: string): string | null {
  const lines = fenced(body.replace(/\r\n?/g, "\n"));
  const start = lines.findIndex((l) => !l.code && /^## Blocked\s*$/.test(l.line));
  if (start < 0) return null;
  const end = lines.findIndex((l, i) => i > start && !l.code && /^##? /.test(l.line));
  return lines
    .slice(start + 1, end < 0 ? undefined : end)
    .map((l) => l.line)
    .join("\n")
    .replace(/<!--[\s\S]*?-->/g, "")
    .trim();
}

/** Questions are `1.`, `2.`, ... at the line start, which `ANSWER ... Q<n>` names; each recommends an answer. */
export function questionErrors(section: string): string[] {
  const questions: { n: number; text: string }[] = [];
  for (const { line, code } of fenced(section)) {
    const n = code ? undefined : line.match(/^(\d+)[.)] /)?.[1];
    if (n) questions.push({ n: Number(n), text: line });
    else if (questions.length) questions[questions.length - 1].text += `\n${line}`;
  }
  if (!questions.length) return ["no-numbered-question"];
  return questions.flatMap(({ n, text }, i) => [
    ...(n === i + 1 ? [] : [`question-number: ${n}, expected ${i + 1}`]),
    ...(/\bRecommendation:\s*\S/i.test(text.replace(/[*_]/g, "")) ? [] : [`question-no-recommendation: Q${n}`]),
  ]);
}

/** No `@name` left for GitHub to link, also when the `@` is an HTML entity, and no open comment that hides the rest. */
export const neutralise = (text: string): string => text.replace(/&#0*64;|&#x0*40;|&commat;|@/gi, "@\u200b").replaceAll("<!--", "&lt;!--");

export const keyOf = (section: string): string => createHash("sha256").update(section).digest("hex");
const keyLine = (key: string): string => `<!-- ah-owner-notice:${key} -->`;

export function noticeBody(owner: string, specId: string, section: string): string {
  return [
    keyLine(keyOf(section)),
    `@${owner} this PR is blocked and needs your answer. Reply on this PR with one comment per question, starting with \`ANSWER ${specId} Q<n>:\`.`,
    neutralise(section),
  ].join("\n\n");
}

/** A notice only when the Actions bot wrote it and the key opens it, so copied text cannot pose as one. */
export function parseNotice(c: Comment): Notice | null {
  if (c.user?.login !== BOT || c.user.type !== "Bot") return null;
  const m = c.body.match(/^<!-- ah-owner-notice:([0-9a-f]{64}) -->\r?\n(.*)/);
  return m && { id: c.id, key: m[1], live: m[2].trim() !== WITHDRAWN_MARK };
}

async function get(api: Api, path: string): Promise<any> {
  const r = await api("GET", path);
  if (r.status !== 200) throw new Error(`GET ${path}: HTTP ${r.status}`);
  return r.body;
}

async function pages(api: Api, path: string): Promise<any[]> {
  const all: any[] = [];
  for (let page = 1; ; page++) {
    const batch = await get(api, `${path}${path.includes("?") ? "&" : "?"}per_page=100&page=${page}`);
    if (!Array.isArray(batch)) throw new Error(`GET ${path}: not a list`);
    all.push(...batch);
    if (batch.length < 100) return all;
  }
}

const notices = async (api: Api, repo: string, pr: number): Promise<Notice[]> =>
  (await pages(api, `repos/${repo}/issues/${pr}/comments`)).flatMap((c) => parseNotice(c) ?? []);

export async function post(api: Api, repo: string, pr: number): Promise<{ posted: boolean; errors: string[] }> {
  const { body, state, head } = await get(api, `repos/${repo}/pulls/${pr}`);
  const section = blockedSection(body ?? "");
  // `withdraw --all` reads only open PRs, so a closed one must never get a notice.
  if (section === null || state !== "open") return { posted: false, errors: [] };
  const errors = questionErrors(section);
  if (errors.length) return { posted: false, errors };
  if ((await notices(api, repo, pr)).some((n) => n.key === keyOf(section))) return { posted: false, errors: [] };
  const specId = String(head.ref).match(/^spec\/(ah-[ig]\d+-s\d+)(?:-|$)/)?.[1].toUpperCase() ?? "<spec-id>";
  const r = await api("POST", `repos/${repo}/issues/${pr}/comments`, { body: noticeBody(repo.split("/")[0], specId, section) });
  if (r.status !== 200 && r.status !== 201) throw new Error(`POST comment on #${pr}: HTTP ${r.status}`);
  return { posted: true, errors: [] };
}

/** `live` is read again from GitHub after the edits, so it does not rest on what the edits answered. */
export async function withdraw(api: Api, repo: string, pr: number | "all"): Promise<{ withdrawn: number; live: number }> {
  const prs: number[] = pr === "all" ? (await pages(api, `repos/${repo}/pulls?state=open`)).map((p) => p.number) : [pr];
  let withdrawn = 0;
  let live = 0;
  for (const n of prs) {
    for (const notice of (await notices(api, repo, n)).filter((x) => x.live)) {
      const body = `${keyLine(notice.key)}\n${WITHDRAWN_MARK}\n\n${WITHDRAWN_TEXT}`;
      const r = await api("PATCH", `repos/${repo}/issues/comments/${notice.id}`, { body }).catch((e: Error) => ({ status: 0, body: e.message }));
      if (r.status === 200) withdrawn++;
      else console.error(`comment ${notice.id} on #${n} not edited: HTTP ${r.status}`);
    }
    live += (await notices(api, repo, n)).filter((x) => x.live).length;
  }
  return { withdrawn, live };
}

export async function main(argv: string[], api: Api = ghApi): Promise<number> {
  const flag = (name: string): string | undefined => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : undefined);
  const emit = (tag: string, o: object) => console.log(`${tag} ${JSON.stringify(o)}`);
  try {
    const repo = flag("--repo") ?? repoOf(".");
    if (!repo) throw new Error("no repository: pass --repo <owner/name>");
    const all = argv.includes("--all");
    const pr = flag("--pr");
    const valid = all ? pr === undefined : /^[1-9]\d*$/.test(pr ?? "");
    if (argv[0] === "post" && valid && !all) {
      const r = await post(api, repo, Number(pr));
      emit("AH_OWNER_NOTICE", { pr: Number(pr), ...r });
      return r.errors.length ? 1 : 0;
    }
    if (argv[0] === "withdraw" && valid) {
      const r = await withdraw(api, repo, all ? "all" : Number(pr));
      emit("AH_OWNER_NOTICE_WITHDRAW", r);
      return r.live === 0 ? 0 : 1;
    }
    throw new Error("usage: owner_notice.ts post --pr <n> | withdraw (--pr <n> | --all)");
  } catch (e) {
    emit("AH_OWNER_NOTICE_ERROR", { error: (e as Error).message });
    return 2;
  }
}

if (import.meta.main) process.exit(await main(process.argv.slice(2)));
