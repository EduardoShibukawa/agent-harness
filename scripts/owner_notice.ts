/**
 * Notice that calls the owner to a blocked PR (AH-I014-S03).
 *
 *   bun scripts/owner_notice.ts post --pr <n>              comment the PR's `## Blocked` questions once
 *
 * Other flag: --repo <owner/name>. The PR body is data: read through the API, never executed.
 * Exits 1 when a question is malformed; an API answer it does not expect is an error (exit 2).
 */
import { createHash } from "node:crypto";
import { type Api, ghApi } from "./exec_queue";
import { repoOf } from "./spec_evidence";

export const BOT = "github-actions[bot]";

interface Comment {
  id: number;
  body: string;
  user: { login: string; type: string } | null;
}

export interface Notice {
  id: number;
  key: string;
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
  const m = c.body.match(/^<!-- ah-owner-notice:([0-9a-f]{64}) -->/);
  return m && { id: c.id, key: m[1] };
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
  if (section === null || state !== "open") return { posted: false, errors: [] };
  const errors = questionErrors(section);
  if (errors.length) return { posted: false, errors };
  if ((await notices(api, repo, pr)).some((n) => n.key === keyOf(section))) return { posted: false, errors: [] };
  const specId = String(head.ref).match(/^spec\/(ah-[ig]\d+-s\d+)(?:-|$)/)?.[1].toUpperCase() ?? "<spec-id>";
  const r = await api("POST", `repos/${repo}/issues/${pr}/comments`, { body: noticeBody(repo.split("/")[0], specId, section) });
  if (r.status !== 200 && r.status !== 201) throw new Error(`POST comment on #${pr}: HTTP ${r.status}`);
  return { posted: true, errors: [] };
}

export async function main(argv: string[], api: Api = ghApi): Promise<number> {
  const flag = (name: string): string | undefined => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : undefined);
  const emit = (tag: string, o: object) => console.log(`${tag} ${JSON.stringify(o)}`);
  try {
    const repo = flag("--repo") ?? repoOf(".");
    if (!repo) throw new Error("no repository: pass --repo <owner/name>");
    const pr = flag("--pr") ?? "";
    if (argv[0] === "post" && /^[1-9]\d*$/.test(pr)) {
      const r = await post(api, repo, Number(pr));
      emit("AH_OWNER_NOTICE", { pr: Number(pr), ...r });
      return r.errors.length ? 1 : 0;
    }
    throw new Error("usage: owner_notice.ts post --pr <n>");
  } catch (e) {
    emit("AH_OWNER_NOTICE_ERROR", { error: (e as Error).message });
    return 2;
  }
}

if (import.meta.main) process.exit(await main(process.argv.slice(2)));
