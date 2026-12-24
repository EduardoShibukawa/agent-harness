/**
 * SPEC pre-check (AH-I006-S01, AC-1 to AC-4). Each test runs on a copy of the fixtures in a private
 * temp dir, through the CLI with --root where the AC asks for it.
 *
 * Run: bun test scripts/spec_check.test.ts   (part of mise run spec-check)
 */
import { expect, test } from "bun:test";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { AUTO_APPROVAL_RULE, GRANDFATHERED, loadSpec, questionRules, specHash, stateRules } from "./spec_check";
import { checkComment } from "./spec_evidence";
import { OWNER_CATEGORIES, SCORE_IDS, parseJudgeOutput } from "./spec_judge";

/** Each test starts several processes (bun, gitleaks); CI runs suites in parallel. */
const TIMEOUT = 60_000;
const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const SCRIPT = join(ROOT, "scripts/spec_check.ts");
const FIX = join(ROOT, "tests/fixtures/intents");
const SPEC = "intents/x/good.spec.md";
const ATTEST = ["--attest", "cmsg_01FixtureGoodQ1"];

/** A temp repo root with the good fixture and the repo's gitleaks config. */
function repo(edit: (spec: string) => string = (s) => s, draftEdit: (d: string) => string = (d) => d): string {
  const root = mkdtempSync(join(tmpdir(), "spec-check-"));
  mkdirSync(join(root, "intents/x"), { recursive: true });
  copyFileSync(join(ROOT, ".gitleaks.toml"), join(root, ".gitleaks.toml"));
  writeFileSync(join(root, SPEC), edit(readFileSync(join(FIX, "good.spec.md"), "utf8")));
  writeFileSync(join(root, "intents/x/good.draft.md"), draftEdit(readFileSync(join(FIX, "good.draft.md"), "utf8")));
  return root;
}

function run(root: string, args: string[], env: Record<string, string> = {}): { code: number; out: string } {
  const p = Bun.spawnSync(["bun", SCRIPT, "--root", root, ...args], { env: { ...process.env, ...env }, stdout: "pipe", stderr: "pipe" });
  return { code: p.exitCode ?? -1, out: p.stdout.toString() + p.stderr.toString() };
}

function fails(root: string, rule: string, env: Record<string, string> = {}): void {
  const r = run(root, [SPEC, ...ATTEST], env);
  expect(r.code).toBe(1);
  expect(r.out).toContain(rule);
}

const ip = ["192", "168", "7", "20"].join(".");

test("AH-I006-S01:AC-1 passes a good SPEC and names the rule for each planted structural defect", () => {
  const good = run(repo(), [SPEC, ...ATTEST]);
  expect(good.out).toContain('"ok":true');
  expect(good.code).toBe(0);
  fails(repo((s) => s.replace("## Gates\n", "## Gate list\n")), "missing-section: Gates");
  fails(repo((s) => s.replace("- [ ] **BC-1**", "- [ ] **AC-9** The output is stable.\n- [ ] **BC-1**")), "ac-without-verifier: AC-9");
  fails(repo((s) => s.replaceAll("BC-1", "AC-3")), "no-boundary-check");
  fails(repo((s) => s.replace(/Touch files:\n\n(- `.*\n)+/, "")), "no-touch-files");
  fails(repo(undefined, (d) => d.replace("~120", "~350")), "slice-over-300: task 2 (350)");
  fails(repo((s) => s.replace("priority: 2\n", "priority: 3\n")), "front-matter-mismatch");
  fails(repo((s) => s.replace(/^Front matter: .*\n/m, "")), "front-matter-line-missing");
}, TIMEOUT);

test("AH-I006-S01:AC-2 fails on non-English prose, a home path, a gitleaks finding, and a missing gitleaks or config", () => {
  fails(repo((s) => s.replace("Out:\n", "Este passo não muda nada.\n\nOut:\n")), "non-english: spec");
  fails(repo(undefined, (d) => d.replace("Schema and fixture repos", "Esquema e repositórios para teste")), "non-english: draft");
  // An owner quote may stay in Portuguese (the good fixture has one in its evidence column).
  expect(run(repo(), [SPEC, ...ATTEST]).code).toBe(0);
  fails(repo((s) => s.replace("Out:\n", "Logs go to /Users/alice/logs.\n\nOut:\n")), "home-path: /Users/alice");
  fails(repo((s) => s.replace("Out:\n", `The server listens on ${ip} for the bench.\n\nOut:\n`)), "gitleaks: homelab-private-ipv4");
  fails(repo(), "gitleaks-missing", { GITLEAKS_BIN: "/nonexistent/gitleaks" });
  const noConfig = repo();
  Bun.spawnSync(["rm", join(noConfig, ".gitleaks.toml")]);
  fails(noConfig, "gitleaks-config-missing");
  // A repo that keeps its rules under .github/ (llm-homelab) is read the same way.
  const github = repo((s) => s.replace("Out:\n", `The server listens on ${ip} for the bench.\n\nOut:\n`));
  mkdirSync(join(github, ".github"));
  Bun.spawnSync(["mv", join(github, ".gitleaks.toml"), join(github, ".github/gitleaks.toml")]);
  fails(github, "gitleaks: homelab-private-ipv4");
}, TIMEOUT);

/** A fake GitHub reader returning one comment. */
const reader =
  (c: Record<string, unknown>) =>
  async (path: string): Promise<unknown> => {
    expect(path).toBe("repos/EduardoShibukawa/agent-harness/issues/comments/42");
    return c;
  };
const owner = { login: "EduardoShibukawa", type: "User" };
const URL42 = "https://github.com/EduardoShibukawa/agent-harness/pull/78#issuecomment-42";
const answer = (body: string, extra: Record<string, unknown> = {}) => ({ body, user: owner, performed_via_github_app: null, ...extra });

test("AH-I006-S01:AC-3 fails on missing answers, bad comment evidence, an API error and an unattested chat id", async () => {
  fails(repo((s) => s.replace("| (a) same code |", "|  |")), "question-unanswered: Q1");
  fails(repo((s) => s.replace('chat:cmsg_01FixtureGoodQ1, "pode ser o mesmo código"', "")), "question-no-evidence: Q1");
  fails(repo((s) => s.replace("| Scope 1, AC-2 |", "|  |")), "question-not-incorporated: Q1");
  const r = run(repo(), [SPEC]);
  expect(r.code).toBe(1);
  expect(r.out).toContain("chat-not-attested: Q1 (cmsg_01FixtureGoodQ1)");

  const forRef = "AH-I900-S01 Q1";
  const ok = await checkComment(URL42, { forRef, quote: "(a) same code", get: reader(answer("ANSWER AH-I900-S01 Q1: (a) same code")) });
  expect(ok).toEqual([]);
  const check = (c: Record<string, unknown>) => checkComment(URL42, { forRef, quote: "(a) same code", get: reader(c) });
  expect(await check(answer("ANSWER AH-I900-S01 Q1: (a) same code", { user: { login: "someone", type: "User" } }))).toContain("comment-wrong-author: someone");
  expect(await check(answer("Answer to Q1: (a) same code"))).toContain("comment-wrong-prefix");
  expect(await check(answer("ANSWER AH-I900-S01 Q2: (a) same code"))).toContain("comment-wrong-question: Q2");
  expect(await check(answer("ANSWER AH-I900-S01 Q1: (a) same code\n\n---\n_Generated by [Claude Code](https://claude.ai/code)_"))).toContain("comment-claude-marker");
  expect(await check(answer("ANSWER AH-I900-S01 Q1: (a) same code", { performed_via_github_app: { slug: "claude" } }))).toContain("comment-app-poster");
  expect(await check(answer("ANSWER AH-I900-S01 Q1: (a) same code", { user: { login: "EduardoShibukawa", type: "Bot" } }))).toContain("comment-app-poster");
  expect(await check(answer("ANSWER AH-I900-S01 Q1: (b) always 0"))).toContain("comment-quote-differs");
  const broken = await checkComment(URL42, {
    forRef,
    get: async () => {
      throw new Error("HTTP 502");
    },
  });
  expect(broken[0]).toStartWith("comment-api-error");

  // The pre-check reads comment evidence through the same rules.
  const root = repo((s) => s.replace('chat:cmsg_01FixtureGoodQ1, "pode ser o mesmo código"', `${URL42}, "(a) same code"`));
  expect(await questionRules(loadSpec(root, SPEC), { get: reader(answer("ANSWER AH-I900-S01 Q1: (a) same code")) })).toEqual([]);
  expect(await questionRules(loadSpec(root, SPEC), { get: reader(answer("ANSWER AH-I900-S01 Q1: (b) always 0")) })).toEqual(["comment-quote-differs (Q1)"]);
}, TIMEOUT);

/** The good fixture moved to `state`, with a judge block on `judgeHash` and an approval on `approvalHash`. */
function judged(
  state: string,
  verdict: string,
  judgeHash: (h: string) => string,
  approvalHash: (h: string) => string = (h) => h,
  edit: (s: string) => string = (s) => s,
): string[] {
  const base = repo(edit);
  const hash = specHash(join(base, SPEC), join(base, "intents/x/good.draft.md"));
  const root = repo((s) =>
    edit(s)
      .replace("state: judging", `state: ${state}`)
      .replace("  verdict: null", `  verdict: ${verdict}`)
      .replace(/(judge:[\s\S]*?)spec_hash: null/, `$1spec_hash: ${judgeHash(hash)}`)
      .replace(/^ {2}spec_hash: null/m, `  spec_hash: ${approvalHash(hash)}`),
  );
  return stateRules(loadSpec(root, SPEC));
}

test("AH-I006-S01:AC-4 checks the judge block, its hash and the approval hash; grandfathers only the approved hashes", () => {
  expect(stateRules(loadSpec(repo((s) => s.replace("state: judging", "state: aligned")), SPEC))).toEqual(["judge-missing"]);
  expect(stateRules(loadSpec(repo((s) => s.replace("state: judging", "state: approved")), SPEC))).toEqual(["judge-missing"]);
  expect(stateRules(loadSpec(repo((s) => s.replace("state: judging", "state: running")), SPEC))).toEqual(["judge-missing"]);
  expect(judged("aligned", "ready_with_caveats", (h) => h)).toEqual([]);
  expect(judged("aligned", "adjust", (h) => h)).toEqual(["judge-blocking: adjust"]);
  expect(judged("aligned", "blocked", (h) => h)).toEqual(["judge-blocking: blocked"]);
  expect(judged("aligned", "ready", () => "0".repeat(64))).toEqual(["judge-stale-hash"]);
  expect(judged("approved", "ready", (h) => h)).toEqual([]);
  expect(judged("approved", "ready", (h) => h, () => "1".repeat(64))).toEqual(["approval-hash-mismatch"]);
  expect(judged("running", "ready", (h) => h, () => "1".repeat(64))).toEqual(["approval-hash-mismatch"]);

  // AH-I006-S01 as approved: passes with no judge block at the approved hash, fails at any other.
  const root = mkdtempSync(join(tmpdir(), "spec-check-"));
  const dir = "intents/2026-12-22-spec-alignment";
  mkdirSync(join(root, dir), { recursive: true });
  for (const f of ["S01-alignment-step.spec.md", "S01-alignment-step.draft.md"]) copyFileSync(join(ROOT, dir, f), join(root, dir, f));
  const rel = `${dir}/S01-alignment-step.spec.md`;
  // Whatever state the repo copy is in now, rebuild the text at the listed hash with no judge
  // block: done criteria unticked (closing ticks them, which changes the hash). It may wait in
  // aligned with no approval; approved needs an approval of that same hash.
  const approvedText = readFileSync(join(root, rel), "utf8").replaceAll("- [x] **", "- [ ] **");
  const withState = (state: string, approval: string) =>
    writeFileSync(
      join(root, rel),
      approvedText
        .replace(/^state: \w+/m, `state: ${state}`)
        .replace(/^approval:[^\n]*\n(?: {2}.*\n)+/m, `approval:\n  spec_hash: ${approval}\n`)
        .replace(/^judge:[^\n]*\n(?: {2}.*\n)+/m, ""),
    );
  withState("aligned", "null");
  const doc = loadSpec(root, rel);
  expect(doc.hash).toBe(GRANDFATHERED["AH-I006-S01"]);
  expect(stateRules(doc)).toEqual([]);
  withState("approved", "null");
  expect(stateRules(loadSpec(root, rel))).toEqual(["judge-missing"]);
  withState("approved", GRANDFATHERED["AH-I006-S01"]);
  expect(stateRules(loadSpec(root, rel))).toEqual([]);
  writeFileSync(join(root, rel), readFileSync(join(root, rel), "utf8").replace("## Why", "## Why\n\nChanged after approval."));
  expect(stateRules(loadSpec(root, rel))).toEqual(["judge-missing"]);
  // AH-I001-S01 at its closed (done) text no longer has the approved hash, so as approved it fails.
  const d1 = "intents/2026-12-22-dogfood-executor";
  mkdirSync(join(root, d1), { recursive: true });
  for (const f of ["S01-piloto-runner.spec.md", "S01-piloto-runner.draft.md"]) copyFileSync(join(ROOT, d1, f), join(root, d1, f));
  const r1 = `${d1}/S01-piloto-runner.spec.md`;
  writeFileSync(join(root, r1), readFileSync(join(root, r1), "utf8").replace("state: done", "state: approved"));
  const doc1 = loadSpec(root, r1);
  expect(doc1.hash).not.toBe(GRANDFATHERED["AH-I001-S01"]);
  expect(stateRules(doc1)).toEqual(["owner-only-missing", "exec-missing", "judge-missing"]);
}, TIMEOUT);

/** The good fixture approved by the coordinator under the owner's rule (AH-I007-S09, Scope 1). */
const coordinator = (s: string): string =>
  s
    .replace("  findings: null", "  findings: null\n  owner_decision: none")
    .replace("  by: null", "  by: coordinator")
    .replace("  evidence: null", `  evidence: run:51268490217\n  rule: ${AUTO_APPROVAL_RULE}`);

test("AH-I007-S09:AC-1 accepts an automatic approval and names the rule for each planted defect", () => {
  const auto = (verdict = "ready", judgeHash = (h: string) => h, approvalHash = (h: string) => h, edit = (s: string) => s) =>
    judged("approved", verdict, judgeHash, approvalHash, (s) => edit(coordinator(s)));
  expect(auto()).toEqual([]);
  expect(judged("running", "ready_with_caveats", (h) => h, (h) => h, coordinator)).toEqual([]);
  expect(auto("adjust")).toEqual(["judge-blocking: adjust"]);
  expect(auto("ready", () => "0".repeat(64))).toEqual(["judge-stale-hash", "approval-hash-mismatch"]);
  expect(auto("ready", (h) => h, () => "1".repeat(64))).toEqual(["approval-hash-mismatch"]);
  expect(auto("ready", (h) => h, (h) => h, (s) => s.replace("| (a) same code |", "|  |"))).toEqual(["auto-approval-open-question: Q1"]);
  expect(auto("ready", (h) => h, (h) => h, (s) => s.replace("owner_only: false", "owner_only: true"))).toEqual(["auto-approval-owner-only"]);
  expect(auto("ready", (h) => h, (h) => h, (s) => s.replace("run:51268490217", "chat:cmsg_01FixtureGoodQ1"))).toEqual(["auto-approval-evidence-not-run"]);
  expect(auto("ready", (h) => h, (h) => h, (s) => s.replace(/\n {2}rule: .*/, ""))).toEqual(["auto-approval-rule-missing"]);
  // An approval in the owner's name is not held to the coordinator's rules.
  expect(judged("approved", "ready", (h) => h, (h) => h, (s) => s.replace("owner_only: false", "owner_only: true"))).toEqual([]);
}, TIMEOUT);

test("AH-I007-S09:AC-2 needs owner_only from aligned on and refuses the coordinator on an owner_only SPEC", () => {
  const noField = (s: string) => s.replace("owner_only: false\n", "");
  expect(judged("aligned", "ready", (h) => h, (h) => h, noField)).toEqual(["owner-only-missing"]);
  expect(judged("approved", "ready", (h) => h, (h) => h, noField)).toEqual(["owner-only-missing"]);
  expect(judged("running", "ready", (h) => h, (h) => h, noField)).toEqual(["owner-only-missing"]);
  expect(judged("aligned", "ready", (h) => h, (h) => h, (s) => s.replace("owner_only: false", "owner_only: maybe"))).toEqual(["owner-only-missing"]);
  // judging and earlier states do not need it yet.
  expect(stateRules(loadSpec(repo(noField), SPEC))).toEqual([]);
  const owners = (s: string) => coordinator(s).replace("owner_only: false", "owner_only: true");
  expect(judged("approved", "ready", (h) => h, (h) => h, owners)).toEqual(["auto-approval-owner-only"]);
  expect(judged("running", "ready", (h) => h, (h) => h, owners)).toEqual(["auto-approval-owner-only"]);
}, TIMEOUT);

/** An owner fixture approved by the coordinator, with the category the judge script reads from `answer`. */
function ownerRules(fixture: string, answer: unknown, ownerOnly = false): string[] {
  const scores = Object.fromEntries(SCORE_IDS.map((id) => [id, 2]));
  const { owner_decision } = parseJudgeOutput(JSON.stringify({ scores, findings: [], verdict: "ready", owner_decision: answer }));
  const doc = loadSpec(FIX, fixture);
  const judge = { verdict: "ready", spec_hash: doc.hash, owner_decision: owner_decision.category };
  const approval = { by: "coordinator", spec_hash: doc.hash, evidence: "run:51268490217", rule: AUTO_APPROVAL_RULE };
  return stateRules({ ...doc, front: { ...doc.front, state: "approved", owner_only: ownerOnly || doc.front.owner_only, judge, approval } });
}

test("AH-I014-S02:AC-1 stops the automatic approval on each owner category and on unsure, and accepts none", () => {
  // Answers written by hand in the judge's format; the real model answers in the self-test (BC-1).
  const answers = JSON.parse(readFileSync(join(FIX, "owner-answers.json"), "utf8"));
  expect(Object.keys(answers)).toEqual([...OWNER_CATEGORIES, "unsure"]);
  for (const [name, answer] of Object.entries(answers)) {
    const fixture = `owner-${name}.spec.md`;
    expect(loadSpec(FIX, fixture).front.owner_only).toBe(false);
    expect(ownerRules(fixture, answer)).toEqual([`auto-approval-owner-decision: ${name}`]);
    expect(ownerRules(fixture, { category: "none", reason: "" })).toEqual([]);
  }
}, TIMEOUT);

test("AH-I014-S02:AC-2 none does not lift owner_only: true, and a missing owner_decision fails", () => {
  expect(ownerRules("owner-money.spec.md", { category: "none", reason: "" }, true)).toEqual(["auto-approval-owner-only"]);
  const without = (s: string) => coordinator(s).replace("\n  owner_decision: none", "");
  for (const state of ["approved", "running"]) expect(judged(state, "ready", (h) => h, (h) => h, without)).toEqual(["auto-approval-owner-decision: missing"]);
  // The owner's own approval keeps today's checks.
  expect(judged("approved", "ready", (h) => h)).toEqual([]);
}, TIMEOUT);

test("AH-I014-S01:AC-1 accepts each executor and names the rule for a missing, unknown or two-value exec", () => {
  const rules = (line: string) => judged("approved", "ready", (h) => h, (h) => h, (s) => s.replace("exec: duet\n", line));
  for (const exec of ["duet", "claude", "opencode", "antigravity", "any"]) expect(rules(`exec: ${exec}\n`)).toEqual([]);
  expect(rules("")).toEqual(["exec-missing"]);
  expect(rules("exec: codex\n")).toEqual(["exec-unknown: codex"]);
  expect(rules("exec: [claude, duet]\n")).toEqual(["exec-multiple"]);
  for (const state of ["aligned", "running"]) expect(judged(state, "ready", (h) => h, (h) => h, (s) => s.replace("exec: duet\n", ""))).toEqual(["exec-missing"]);
}, TIMEOUT);

test("AH-I014-S03:AC-1 the issue form has its three required fields; an issue-born SPEC needs its Request", () => {
  const form = Bun.YAML.parse(readFileSync(join(ROOT, ".github/ISSUE_TEMPLATE/request.yml"), "utf8")) as any;
  expect(form.name && form.description).toBeTruthy();
  expect(form.body.map((f: any) => [f.id, f.type, f.validations.required])).toEqual([
    ["kind", "dropdown", true],
    ["want", "textarea", true],
    ["done", "textarea", true],
  ]);
  expect(form.body[0].attributes.options).toEqual(["epic", "bug", "intention"]);

  const request = "## Request\n\n> ### Kind\n>\n> intention\n>\n> “Quero o resultado em \"JSON\", não em texto.”\n\n";
  const born = (text = request, issue = 12) =>
    repo(
      (s) =>
        s
          .replaceAll("AH-I900-S01", "AH-G12-S01")
          .replace("intent: AH-I900\n", `intent: https://github.com/EduardoShibukawa/agent-harness/issues/${issue}\n`)
          .replace("## Why\n", `${text}## Why\n`),
      (d) => d.replaceAll("AH-I900-S01", "AH-G12-S01"),
    );
  expect(run(born(), [SPEC, ...ATTEST]).out).toContain('"ok":true');
  fails(born(""), "missing-section: Request");
  fails(born("## Request\n\n"), "missing-section: Request");
  fails(born(request, 13), "issue-id-mismatch: AH-G12-S01");
}, TIMEOUT);

test("AH-I014-S03:AC-3 rejects an ANSWER from another account, a bot and Claude, and the question stays open", async () => {
  const root = repo((s) => s.replace('chat:cmsg_01FixtureGoodQ1, "pode ser o mesmo código"', `${URL42}, "(a) same code"`));
  const rules = (c: Record<string, unknown>) => questionRules(loadSpec(root, SPEC), { get: reader(c) });
  const rejected: Record<string, string[]> = {
    "other-account": ["comment-wrong-author: someone-else (Q1)"],
    "bot-account": ["comment-wrong-author: github-actions[bot] (Q1)", "comment-app-poster (Q1)"],
    // The Claude footer also makes the recorded quote differ.
    claude: ["comment-claude-marker (Q1)", "comment-quote-differs (Q1)"],
  };
  for (const [name, errors] of Object.entries(rejected)) {
    expect(await rules(JSON.parse(readFileSync(join(FIX, `answers/${name}.json`), "utf8")))).toEqual(errors);
  }
  // The same words from the owner close it, so only who wrote them made the difference.
  expect(await rules(answer("ANSWER AH-I900-S01 Q1: (a) same code"))).toEqual([]);
}, TIMEOUT);
