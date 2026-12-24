/**
 * Deterministic SPEC pre-check (AH-I006-S01, Scope 4). Fail-closed; runs before any model call.
 *
 *   bun scripts/spec_check.ts [--root <dir>] <spec.md> [--attest <cmsg_id>]...
 *       structure, language, leaks, slice sizes, front matter line, owner answers, state rules
 *   bun scripts/spec_check.ts [--root <dir>] --all
 *       state rules for every intents/<dir>/*.spec.md (the `mise run spec-check` gate)
 *   bun scripts/spec_check.ts [--root <dir>] --comment <url|issuecomment-id> --for "<spec-id> Q<n>"
 *       one PR comment as an owner answer
 *
 * The scripts name no repo: `--root` is the checkout that holds the SPEC, so llm-homelab can call
 * them on its own files. Prints `AH_SPEC_CHECK {json}`; exits 1 when any rule fails.
 */
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { createHash } from "node:crypto";
import { type GhGet, checkComment, repoOf } from "./spec_evidence";

export const REQUIRED_SECTIONS = [
  "Why",
  "Scope",
  "Done when",
  "Verifier",
  "Gates",
  "Dependencies and order",
  "Size and risk",
  "Risks and rollback",
  "Questions for the owner",
];
export const STATES = ["draft", "questions", "judging", "aligned", "approved", "running", "blocked", "done", "dropped"];
export const PASSING_VERDICTS = ["ready", "ready_with_caveats"];
export const MAX_SLICE = 300;
/** Who may run a SPEC (AH-I014-S01). `exec` is outside `spec_hash`, so rerouting keeps the approval. */
export const EXECUTORS = ["duet", "claude", "opencode", "antigravity", "any"];
/** The owner's rule that lets a passing judge run approve a SPEC (AH-I007-S09, Scope 1). */
export const AUTO_APPROVAL_RULE = "chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEH36x7UavzaiGUKWWVJtES8";
/** Approved before the judge existed: they pass with no `judge` block only at these hashes (AC-4). */
export const GRANDFATHERED: Record<string, string> = {
  "AH-I001-S01": "a1eafa207d07ba18d8f9f7a3b29b521898aa435573a1641bd39ebb0c744bdd7e",
  "AH-I006-S01": "c330e21f677813001a44a8e3cf9f82326f92b01db6d197d0d176c3ccd4d37de8",
};

export interface SpecDoc {
  path: string;
  draftPath: string | null;
  front: Record<string, any>;
  body: string;
  draftBody: string;
  hash: string;
}

const SEP = Buffer.from("\n---\n");

/** The text below the top block, as the README's hash command splits it. */
function below(buf: Buffer): Buffer {
  const i = buf.indexOf(SEP);
  return i < 0 ? Buffer.alloc(0) : buf.subarray(i + SEP.length);
}

/** sha256 of the SPEC and DRAFT text below their top blocks (intents/README.md). */
export function specHash(specPath: string, draftPath: string | null): string {
  const h = createHash("sha256").update(below(readFileSync(specPath)));
  if (draftPath) h.update(below(readFileSync(draftPath)));
  return h.digest("hex");
}

export function loadSpec(root: string, rel: string): SpecDoc {
  const path = resolve(root, rel);
  const text = readFileSync(path, "utf8");
  const m = text.match(/^---\n([\s\S]*?)\n---\n/);
  if (!m) throw new Error(`no front matter in ${rel}`);
  const front = (Bun.YAML.parse(m[1]) ?? {}) as Record<string, any>;
  const draftPath = typeof front.draft === "string" ? join(dirname(path), front.draft) : null;
  if (draftPath && !existsSync(draftPath)) throw new Error(`draft not found: ${front.draft}`);
  const draftText = draftPath ? readFileSync(draftPath, "utf8") : "";
  return {
    path,
    draftPath,
    front,
    body: text.slice(m[0].length),
    draftBody: below(Buffer.from(draftText)).toString(),
    hash: specHash(path, draftPath),
  };
}

/** Text of a `## <name>` section, up to the next `## ` heading. */
export function section(body: string, name: string): string | null {
  const lines = body.split("\n");
  const start = lines.findIndex((l) => l.trim() === `## ${name}`);
  if (start < 0) return null;
  const end = lines.findIndex((l, i) => i > start && /^## /.test(l));
  return lines.slice(start + 1, end < 0 ? undefined : end).join("\n");
}

const codeBlocks = (text: string): string => [...text.matchAll(/```[^\n]*\n([\s\S]*?)```/g)].map((m) => m[1]).join("\n");

/** Rows of the first markdown table whose header has `headerCell`, as trimmed cells. */
export function tableRows(text: string, headerCell: string): string[][] | null {
  const lines = text.split("\n");
  const h = lines.findIndex((l) => l.trim().startsWith("|") && l.split("|").some((c) => c.trim() === headerCell));
  if (h < 0) return null;
  const body: string[] = [];
  for (const l of lines.slice(h + 2)) {
    if (!l.trim().startsWith("|")) break;
    body.push(l);
  }
  const cells = (l: string) => l.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
  return [lines[h], ...body].map(cells);
}

const PT_WORDS = /\b(não|nao|você|voce|também|tambem|está|então|porque|isso|pelo|pela|uma|com|para|que|quando|ainda|depois)\b/;
const PT_CHARS = /[ãõçáéíóúâêôàÃÕÇÁÉÍÓÚÂÊÔ]/;

/** Owner quotes are the only text allowed in another language; code and URLs are not prose. */
const stripQuotes = (s: string): string =>
  s
    .replace(/```[\s\S]*?```/g, "")
    .replace(/`[^`\n]*`/g, "``")
    .replace(/https?:\/\/\S+/g, "")
    .replace(/"[^"\n]*"/g, '""')
    .replace(/“[^”\n]*”/g, '""');

export function languageRules(doc: SpecDoc): string[] {
  const errors: string[] = [];
  for (const [name, text] of [["spec", doc.body], ["draft", doc.draftBody]]) {
    for (const line of stripQuotes(text).split("\n")) {
      const m = line.match(PT_CHARS) ?? line.toLowerCase().match(PT_WORDS);
      if (m) {
        errors.push(`non-english: ${name}: ${line.trim().slice(0, 80)}`);
        break;
      }
    }
  }
  const home = `${doc.body}\n${doc.draftBody}`.match(/\/(?:Users|home)\/[A-Za-z][\w.-]*/);
  if (home) errors.push(`home-path: ${home[0]}`);
  return errors;
}

/** Where a repo keeps its gitleaks rules: agent-harness at the root, llm-homelab under `.github/`. */
export const GITLEAKS_CONFIGS = [".gitleaks.toml", ".github/gitleaks.toml"];

/** gitleaks with the repo's own rules (secrets, addresses, hostnames, ports). Missing tool or config fails. */
export function leakRules(root: string, doc: SpecDoc): string[] {
  const found = GITLEAKS_CONFIGS.map((c) => join(root, c)).find((c) => existsSync(c));
  if (!found) return ["gitleaks-config-missing"];
  const config = found;
  const bin = process.env.GITLEAKS_BIN ?? "gitleaks";
  const dir = mkdtempSync(join(tmpdir(), "spec-leaks-"));
  try {
    writeFileSync(join(dir, basename(doc.path)), readFileSync(doc.path));
    if (doc.draftPath) writeFileSync(join(dir, basename(doc.draftPath)), readFileSync(doc.draftPath));
    const report = join(dir, "report.json.out");
    const args = [bin, "dir", dir, "--config", config, "--no-banner", "--redact", "--log-level", "error", "--exit-code", "3", "--report-format", "json", "--report-path", report];
    let p: ReturnType<typeof Bun.spawnSync>;
    try {
      p = Bun.spawnSync(args, { stdout: "pipe", stderr: "pipe" });
    } catch {
      return ["gitleaks-missing"];
    }
    if (p.exitCode === 0) return [];
    if (p.exitCode !== 3) return [`gitleaks-error: exit ${p.exitCode}`];
    const found = JSON.parse(readFileSync(report, "utf8")) as { RuleID: string; File: string }[];
    return found.length ? found.map((f) => `gitleaks: ${f.RuleID} in ${basename(f.File)}`) : ["gitleaks-error: findings without report"];
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Structure: sections, verifiable ACs, a boundary check, touch files, slice sizes, front matter line. */
export function structureRules(doc: SpecDoc): string[] {
  const errors: string[] = [];
  for (const name of REQUIRED_SECTIONS) if (section(doc.body, name) === null) errors.push(`missing-section: ${name}`);
  const done = section(doc.body, "Done when") ?? "";
  const ids = [...done.matchAll(/\*\*((?:AC|BC)-\d+)\*\*/g)].map((m) => m[1]);
  if (!ids.some((id) => id.startsWith("AC-"))) errors.push("no-acceptance-criteria");
  if (!ids.some((id) => id.startsWith("BC-"))) errors.push("no-boundary-check");
  const verifier = codeBlocks(section(doc.body, "Verifier") ?? "");
  for (const id of ids) if (!new RegExp(`\\b${id}\\b`).test(verifier)) errors.push(`ac-without-verifier: ${id}`);
  const size = section(doc.body, "Size and risk") ?? "";
  if (!/^Touch files:\s*\n+(?:- `[^`]+`.*\n?)+/m.test(size)) errors.push("no-touch-files");
  const rows = tableRows(doc.draftBody, "Size (diff lines)");
  if (!rows) errors.push("no-slice-sizes");
  else {
    const col = rows[0].indexOf("Size (diff lines)");
    for (const r of rows.slice(1)) {
      const n = Number((r[col] ?? "").replace(/[~\s,]/g, ""));
      if (!Number.isFinite(n) || r[col] === "") errors.push(`slice-size-missing: task ${r[0]}`);
      else if (n > MAX_SLICE) errors.push(`slice-over-${MAX_SLICE}: task ${r[0]} (${n})`);
    }
  }
  const line = (section(doc.body, "Dependencies and order") ?? "").match(/^Front matter: depends_on: (.+?); needs_mac: (\w+); priority: (\d+)\.?\s*$/m);
  const deps = Array.isArray(doc.front.depends_on) ? doc.front.depends_on.join(", ") : "";
  if (!line) errors.push("front-matter-line-missing");
  else if (line[1] !== (deps || "none") || line[2] !== String(doc.front.needs_mac) || Number(line[3]) !== doc.front.priority)
    errors.push("front-matter-mismatch");
  return errors;
}

/** A SPEC born from an issue (AH-I014-S03): `AH-G<issue>-S<nn>`, the issue URL as intent, and its text copied. */
export function issueRules(doc: SpecDoc): string[] {
  const id = String(doc.front.id);
  const url = String(doc.front.intent).match(/^https:\/\/github\.com\/[^/\s]+\/[^/\s]+\/issues\/(\d+)$/);
  if (!id.startsWith("AH-G") && !url) return [];
  const errors: string[] = [];
  const issue = id.match(/^AH-G(\d+)-S\d{2}$/)?.[1];
  if (!issue || url?.[1] !== issue) errors.push(`issue-id-mismatch: ${id}`);
  if (!section(doc.body, "Request")?.trim()) errors.push("missing-section: Request");
  return errors;
}

export interface QuestionOpts {
  /** chat ids the session read again and confirmed as the owner's answer. */
  attested?: Set<string>;
  get?: GhGet;
  repo?: string | null;
}

/** Every question has an answer, checkable evidence with the owner's words, and a place in the text. */
export async function questionRules(doc: SpecDoc, opts: QuestionOpts = {}): Promise<string[]> {
  const text = section(doc.body, "Questions for the owner");
  if (text === null) return [];
  const rows = tableRows(text, "Incorporated in");
  if (!rows) return /\bNone\b/.test(text) ? [] : ["questions-table-missing"];
  const head = rows[0];
  const col = (n: string) => head.indexOf(n);
  if (["#", "Answer", "Evidence", "Incorporated in"].some((n) => col(n) < 0)) return ["questions-table-bad-header"];
  const errors: string[] = [];
  for (const r of rows.slice(1)) {
    const q = r[col("#")];
    if (!r[col("Answer")]) errors.push(`question-unanswered: ${q}`);
    if (!r[col("Incorporated in")]) errors.push(`question-not-incorporated: ${q}`);
    const ev = r[col("Evidence")];
    if (!ev) {
      errors.push(`question-no-evidence: ${q}`);
      continue;
    }
    const m = ev.match(/^(chat:(cmsg_[A-Za-z0-9]+)|https:\/\/github\.com\/[^\s,]+)\s*,\s*["“]([^"”]+)["”]/);
    if (!m) errors.push(`question-bad-evidence: ${q}`);
    else if (m[2]) {
      if (!opts.attested?.has(m[2])) errors.push(`chat-not-attested: ${q} (${m[2]})`);
    } else {
      const forRef = `${doc.front.id} ${q}`;
      for (const e of await checkComment(m[1], { forRef, quote: m[3], repo: opts.repo, get: opts.get })) errors.push(`${e} (${q})`);
    }
  }
  return errors;
}

/** Questions for the owner with no answer or no evidence, from the table alone (no API call). */
export function openQuestions(doc: SpecDoc): string[] {
  const text = section(doc.body, "Questions for the owner");
  if (text === null) return [];
  const rows = tableRows(text, "Incorporated in");
  if (!rows) return /\bNone\b/.test(text) ? [] : ["table"];
  const [head, ...body] = rows;
  const col = (n: string) => head.indexOf(n);
  return body.filter((r) => !r[col("Answer")] || !r[col("Evidence")]).map((r) => r[col("#")]);
}

/**
 * An approval by the coordinator stands only on a judge run, under the owner's rule, for a SPEC
 * that is not the owner's alone, by its author and by the judge (AH-I014-S02, Scope 4), and has no
 * open question (AH-I007-S09, Scope 4).
 */
export function approvalRules(doc: SpecDoc): string[] {
  const approval = doc.front.approval ?? {};
  if (approval.by !== "coordinator") return [];
  const errors: string[] = [];
  if (doc.front.owner_only !== false) errors.push("auto-approval-owner-only");
  const decision = doc.front.judge?.owner_decision ?? "missing";
  if (decision !== "none") errors.push(`auto-approval-owner-decision: ${decision}`);
  if (!/^run:\d+$/.test(String(approval.evidence ?? ""))) errors.push("auto-approval-evidence-not-run");
  if (approval.rule !== AUTO_APPROVAL_RULE) errors.push("auto-approval-rule-missing");
  for (const q of openQuestions(doc)) errors.push(`auto-approval-open-question: ${q}`);
  return errors;
}

/** Exactly one known executor (AH-I014-S01, Scope 1). */
export function execRules(front: Record<string, any>): string[] {
  const exec = front.exec;
  if (exec === undefined || exec === null || exec === "") return ["exec-missing"];
  if (Array.isArray(exec)) return ["exec-multiple"];
  return EXECUTORS.includes(exec) ? [] : [`exec-unknown: ${exec}`];
}

/**
 * aligned/approved/running need `owner_only`, `exec`, a non-blocking verdict on the current text, and
 * (approved/running) an approval of that text; an approval by the coordinator meets approvalRules.
 */
export function stateRules(doc: SpecDoc): string[] {
  const { state, id } = doc.front;
  if (!STATES.includes(state)) return [`unknown-state: ${state}`];
  if (!["aligned", "approved", "running"].includes(state)) return [];
  const errors: string[] = typeof doc.front.owner_only === "boolean" ? [] : ["owner-only-missing"];
  errors.push(...execRules(doc.front));
  const judge = doc.front.judge && doc.front.judge.verdict ? doc.front.judge : null;
  const approvalHash = doc.front.approval?.spec_hash ?? null;
  // The bootstrap SPEC cannot be judged by the judge it builds: at its listed hash it may wait
  // in aligned for the owner's approval, and later states need that approval of the same hash.
  if (!judge && GRANDFATHERED[id] === doc.hash && (state === "aligned" || approvalHash === doc.hash)) return errors;
  if (!judge) return [...errors, "judge-missing"];
  if (!PASSING_VERDICTS.includes(judge.verdict)) errors.push(`judge-blocking: ${judge.verdict}`);
  if (judge.spec_hash !== doc.hash) errors.push("judge-stale-hash");
  if (state !== "aligned" && approvalHash !== judge.spec_hash) errors.push("approval-hash-mismatch");
  if (state !== "aligned") errors.push(...approvalRules(doc));
  return errors;
}

export interface CheckOpts extends QuestionOpts {}

export async function checkSpec(root: string, rel: string, opts: CheckOpts = {}): Promise<string[]> {
  let doc: SpecDoc;
  try {
    doc = loadSpec(root, rel);
  } catch (e) {
    return [`unreadable: ${(e as Error).message}`];
  }
  return [
    ...structureRules(doc),
    ...issueRules(doc),
    ...languageRules(doc),
    ...leakRules(root, doc),
    ...(await questionRules(doc, { repo: repoOf(root), ...opts })),
    ...stateRules(doc),
  ];
}

/** Every `intents/<dir>/*.spec.md` under root. */
export function allSpecs(root: string): string[] {
  const base = join(root, "intents");
  if (!existsSync(base)) return [];
  return readdirSync(base, { withFileTypes: true })
    .filter((d) => d.isDirectory() && !d.name.startsWith("_"))
    .flatMap((d) => readdirSync(join(base, d.name)).filter((f) => f.endsWith(".spec.md")).map((f) => join("intents", d.name, f)))
    .sort();
}

export function checkAll(root: string): Record<string, string[]> {
  const out: Record<string, string[]> = {};
  for (const rel of allSpecs(root)) {
    try {
      out[rel] = stateRules(loadSpec(root, rel));
    } catch (e) {
      out[rel] = [`unreadable: ${(e as Error).message}`];
    }
  }
  return out;
}

function flag(args: string[], name: string): string | undefined {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
}

async function main(argv: string[]): Promise<number> {
  const root = resolve(flag(argv, "--root") ?? ".");
  const emit = (o: object, ok: boolean) => {
    console.log(`AH_SPEC_CHECK ${JSON.stringify({ ok, ...o })}`);
    return ok ? 0 : 1;
  };
  if (argv.includes("--all")) {
    const res = checkAll(root);
    return emit({ specs: res }, Object.values(res).every((e) => e.length === 0));
  }
  const comment = flag(argv, "--comment");
  if (comment) {
    const forRef = flag(argv, "--for");
    if (!forRef) return emit({ errors: ["--for is required"] }, false);
    const errors = await checkComment(comment, { forRef, quote: flag(argv, "--quote"), repo: repoOf(root) });
    return emit({ comment, for: forRef, errors }, errors.length === 0);
  }
  const values = new Set(["--root", "--attest"].flatMap((f) => argv.flatMap((a, i) => (argv[i - 1] === f ? [a] : []))));
  const spec = argv.find((a) => !a.startsWith("--") && !values.has(a));
  if (!spec) return emit({ errors: ["usage: spec_check.ts [--root <dir>] <spec.md> [--attest <cmsg_id>]... | --all | --comment <ref> --for <ref>"] }, false);
  const attested = new Set(argv.flatMap((a, i) => (argv[i - 1] === "--attest" ? [a] : [])));
  const errors = await checkSpec(root, spec, { attested });
  return emit({ spec, errors }, errors.length === 0);
}

if (import.meta.main) process.exit(await main(process.argv.slice(2)));
