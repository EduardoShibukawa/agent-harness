/**
 * Blocked notice (AH-I014-S03, AC-2 and AC-5) against a fake GitHub that keeps its comments.
 * The real notice and its withdrawal are BC-1 and BC-2.
 *
 * Run: bun test scripts/owner_notice.test.ts   (part of mise run spec-check)
 */
import { expect, spyOn, test } from "bun:test";
import type { Api } from "./exec_queue";
import { BOT, main, noticeBody } from "./owner_notice";

const REPO = "EduardoShibukawa/agent-harness";
const QUESTIONS = "1. Keep the old flag?\n   **Recommendation:** no.\n2. Which name?\n   Recommendation: `notice`.";
const blocked = (text = QUESTIONS) => `## Result\n\nx\n\n## Blocked\n\n${text}\n\n## Risk and rollback\n\nnone\n`;

interface Row {
  id: number;
  pr: number;
  body: string;
  user: { login: string; type: string };
}

/** Open PRs by number, their comments, and the calls that wrote something. */
class GitHub {
  rows: Row[] = [];
  writes: string[] = [];
  failEdit = 0;
  state = "open";
  constructor(public prs: Record<number, string | null>) {}

  add(pr: number, body: string, login = BOT, type = "Bot"): number {
    this.rows.push({ id: this.rows.length + 1, pr, body, user: { login, type } });
    return this.rows.length;
  }
  body = (id: number): string => this.rows[id - 1].body;

  api: Api = async (method, path, payload) => {
    const ok = (body: unknown) => ({ status: 200, body });
    const text = (payload as { body: string } | undefined)?.body ?? "";
    if (method !== "GET") this.writes.push(`${method} ${path.replace(`repos/${REPO}/`, "")}`);
    const comments = path.match(/\/issues\/(\d+)\/comments/);
    if (method === "POST" && comments) return ok({ id: this.add(Number(comments[1]), text) });
    if (method === "PATCH") {
      const id = Number(path.match(/\/issues\/comments\/(\d+)$/)?.[1]);
      if (id === this.failEdit) return { status: 403, body: "" };
      this.rows[id - 1].body = text;
      return ok({});
    }
    const page = Number(path.match(/[?&]page=(\d+)/)?.[1] ?? 1);
    const slice = (all: unknown[]) => ok(all.slice((page - 1) * 100, page * 100));
    if (comments) return slice(this.rows.filter((r) => r.pr === Number(comments[1])));
    if (path.includes("/pulls?state=open")) return slice(Object.keys(this.prs).map((n) => ({ number: Number(n) })));
    const pr = Number(path.match(/\/pulls\/(\d+)$/)?.[1]);
    if (pr in this.prs) return ok({ body: this.prs[pr], state: this.state, head: { ref: "spec/ah-i900-s01-close" } });
    return { status: 404, body: "" };
  };
}

/** Runs the CLI and returns its exit code and result line. */
async function run(gh: GitHub, ...args: string[]): Promise<{ code: number; out: string }> {
  const log = spyOn(console, "log").mockImplementation(() => {});
  const err = spyOn(console, "error").mockImplementation(() => {});
  try {
    const code = await main([...args, "--repo", REPO], gh.api);
    return { code, out: log.mock.calls.flat().join("\n") };
  } finally {
    log.mockRestore();
    err.mockRestore();
  }
}

test("AH-I014-S03:AC-2 posts once per set of questions, only the owner is mentioned, and a question needs a recommendation", async () => {
  const gh = new GitHub({ 7: blocked() });
  const post = () => run(gh, "post", "--pr", "7");
  // Someone else's copy of the key, and more than one page of comments, do not change the count.
  gh.add(7, noticeBody("EduardoShibukawa", "AH-I900-S01", QUESTIONS), "someone", "User");
  for (let i = 0; i < 99; i++) gh.add(7, "talk", "someone", "User");
  expect((await post()).out).toContain('"posted":true');
  const first = gh.body(101);
  expect(first).toStartWith("<!-- ah-owner-notice:");
  expect(first).toContain("@EduardoShibukawa this PR is blocked");
  expect(first).toContain("ANSWER AH-I900-S01 Q<n>:");
  expect(first).toEndWith(QUESTIONS);
  // Same questions: a rerun, a web edit (CRLF) and a change elsewhere in the body post nothing.
  for (const body of [blocked(), blocked().replaceAll("\n", "\r\n"), `new intro\n\n${blocked()}`]) {
    gh.prs[7] = body;
    expect(await post()).toEqual({ code: 0, out: 'AH_OWNER_NOTICE {"pr":7,"posted":false,"errors":[]}' });
  }
  gh.prs[7] = blocked(QUESTIONS.replace("old flag", "new flag"));
  expect((await post()).out).toContain('"posted":true');
  expect((await post()).out).toContain('"posted":false');
  expect(gh.writes).toHaveLength(2);

  // Mentions, plain or as entities or split by a comment, and an open comment that would hide text.
  gh.prs[7] = blocked("1. Ask @alice, &#64;bob, &#x40;carol, &commat;dave, @org/team or &#<!-- -->64;erin? <!--\n   Recommendation: no.");
  expect((await post()).out).toContain('"posted":true');
  const text = gh.body(gh.rows.length);
  expect(text.match(/@[\w-]+/g)).toEqual(["@EduardoShibukawa"]);
  expect(text).not.toMatch(/&#|&commat/);
  expect(text.match(/<!--/g)).toHaveLength(1);

  const rejects = async (body: string, error: string) => {
    gh.prs[7] = body;
    const before = gh.writes.length;
    const r = await post();
    expect(r.code).toBe(1);
    expect(r.out).toContain(error);
    expect(gh.writes).toHaveLength(before);
  };
  await rejects(blocked("1. First?\n   Recommendation: yes.\n2. Second?"), "question-no-recommendation: Q2");
  await rejects(blocked("1. First?\n   **Recommendation:**"), "question-no-recommendation: Q1");
  await rejects(blocked("1. First?\n   Recommendation: a.\n1. Second?\n   Recommendation: b."), "question-number: 1, expected 2");
  await rejects(blocked("What now?"), "no-numbered-question");

  // Not blocked: no section, an empty body, an example in a code fence, or a closed PR.
  const writes = gh.writes.length;
  for (const body of ["## Result\n", null, `\`\`\`md\n${blocked()}\n\`\`\`\n`]) {
    gh.prs[7] = body;
    expect((await post()).code).toBe(0);
  }
  gh.prs[7] = blocked("1. Closed?\n   Recommendation: yes.");
  gh.state = "closed";
  expect((await post()).code).toBe(0);
  expect(gh.writes).toHaveLength(writes);
  expect((await run(gh, "post", "--pr", "8")).code).toBe(2);
});

test("AH-I014-S03:AC-5 withdraw --all edits only live notices, asks for nothing, repeats nothing and reports a failed edit", async () => {
  const live = noticeBody("EduardoShibukawa", "AH-I900-S01", QUESTIONS);
  const repo = async () => {
    const gh = new GitHub({ 7: blocked(), 8: blocked() });
    gh.add(7, live);
    // Questions that quote the withdrawn marker do not make a live notice look withdrawn.
    gh.add(8, noticeBody("EduardoShibukawa", "AH-I900-S02", "1. Is ah-owner-notice-withdrawn right?\n   Recommendation: yes."));
    gh.add(8, live);
    await run(gh, "withdraw", "--pr", "8");
    gh.rows[1].body = noticeBody("EduardoShibukawa", "AH-I900-S02", "1. Is ah-owner-notice-withdrawn right?\n   Recommendation: yes.");
    gh.add(7, live, "EduardoShibukawa", "User");
    gh.add(8, live, "other[bot]", "Bot");
    gh.add(8, "a report by another workflow");
    gh.writes = [];
    return gh;
  };
  const gh = await repo();
  const before = gh.rows.map((r) => r.body);
  expect(await run(gh, "withdraw", "--all")).toEqual({ code: 0, out: 'AH_OWNER_NOTICE_WITHDRAW {"withdrawn":2,"live":0}' });
  expect(gh.writes).toEqual(["PATCH issues/comments/1", "PATCH issues/comments/2"]);
  expect(gh.rows.slice(2).map((r) => r.body)).toEqual(before.slice(2));
  for (const id of [1, 2]) {
    expect(gh.body(id).split("\n")[0]).toBe(before[id - 1].split("\n")[0]);
    expect(gh.body(id)).toContain("ah-owner-notice-withdrawn");
    expect(gh.body(id)).toMatch(/^Withdrawn: this notice no longer needs an answer here\. .* answer them in the chat\.$/m);
    expect(gh.body(id)).not.toContain("@");
  }
  expect(await run(gh, "withdraw", "--all")).toEqual({ code: 0, out: 'AH_OWNER_NOTICE_WITHDRAW {"withdrawn":0,"live":0}' });
  expect(gh.writes).toHaveLength(2);
  // A withdrawn notice still holds its key, so an edit of the PR does not call the owner again.
  expect((await run(gh, "post", "--pr", "7")).out).toContain('"posted":false');

  const failing = await repo();
  failing.failEdit = 1;
  expect(await run(failing, "withdraw", "--all")).toEqual({ code: 1, out: 'AH_OWNER_NOTICE_WITHDRAW {"withdrawn":1,"live":1}' });
  expect((await run(failing, "withdraw", "--all", "--pr", "7")).code).toBe(2);
  expect((await run(failing, "withdraw")).code).toBe(2);
});
