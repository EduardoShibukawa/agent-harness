/**
 * Render a rubric v3 review (docs/review/RUBRIC.md §1, §3, §4) from one scorecard, so the PR
 * comment and the two artifacts never disagree (AH-I007-S02, Scope 2).
 *
 *   bun scripts/review_render.ts <scorecard.json> --out <dir>
 *       writes <dir>/review.md, <dir>/fixes.md and <dir>/comment.md; exits 1 on a bad scorecard
 *
 * Scorecard (JSON):
 *   { "pr": 81, "sha": "<40 hex>", "risk_class": "low|medium|high|critical", "reviewer": "...",
 *     "ci": "...", "verdict": "Ready to merge|Adjust first|Blocked",
 *     "criteria": { "<ID>": { "score": 0|1|2|"n/a", "evidence": "..." }, ... every ID below },
 *     "findings": ["top finding, with criterion ID", ...],
 *     "subtraction": ["answer to question 1", ... 4 answers],
 *     "suggestions": ["..."], "risks": ["..."],
 *     "fixes": [{ "what": "...", "why": "...", "criterion": "ID" }] }
 */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** Rubric v3 Part B criteria by dimension (RUBRIC.md §3.2). */
export const DIMENSIONS: Record<string, string[]> = {
  Scope: ["E1", "E2", "E3", "E4", "E5"],
  Architecture: ["PA1", "PA2", "PA3"],
  Design: ["PD1", "PD2", "PD3", "PD4"],
  Tests: ["PT1", "PT2", "PT3", "PT4"],
  "Anti-slop": ["PS1", "PS2", "PS3", "PS4", "PS5"],
  Security: ["SG1"],
  Docs: ["PDo1", "PDo2"],
  Agents: ["PAI1", "PAI2", "PAI3", "PAI4"],
};
export const VERDICTS = ["Ready to merge", "Adjust first", "Blocked"];
/** A 0 on any of these blocks whatever the score (RUBRIC.md §3.4). */
const BLOCKING = ["PT3", "PS4", "SG1"];

export interface Criterion {
  score: 0 | 1 | 2 | "n/a";
  evidence: string;
}
export interface Scorecard {
  pr: number;
  sha: string;
  risk_class: string;
  reviewer: string;
  ci: string;
  verdict: string;
  criteria: Record<string, Criterion>;
  findings: string[];
  subtraction: string[];
  suggestions?: string[];
  risks?: string[];
  fixes: { what: string; why: string; criterion: string }[];
}

export interface Rendered {
  overall: number;
  dimensions: Record<string, number | null>;
  review: string;
  fixes: string;
  comment: string;
}

/** Problems that make the scorecard unusable; empty when it can be rendered. */
export function problems(s: Scorecard): string[] {
  const errors: string[] = [];
  if (!Number.isInteger(s.pr) || s.pr < 1) errors.push("pr: must be a PR number");
  if (!/^[0-9a-f]{40}$/.test(s.sha ?? "")) errors.push("sha: must be a full commit SHA");
  if (!VERDICTS.includes(s.verdict)) errors.push(`verdict: must be one of ${VERDICTS.join(", ")}`);
  for (const id of Object.values(DIMENSIONS).flat()) {
    const c = s.criteria?.[id];
    if (!c) errors.push(`criterion missing: ${id}`);
    else if (![0, 1, 2, "n/a"].includes(c.score)) errors.push(`criterion ${id}: score must be 0, 1, 2 or n/a`);
    else if (c.score === "n/a" && !c.evidence?.trim()) errors.push(`criterion ${id}: n/a needs a reason`);
  }
  if (!Array.isArray(s.subtraction) || s.subtraction.length !== 4) errors.push("subtraction: answer all four questions");
  if (!Array.isArray(s.findings)) errors.push("findings: must be a list");
  if (!Array.isArray(s.fixes)) errors.push("fixes: must be a list");
  if (errors.length) return errors;
  const blocked = BLOCKING.filter((id) => s.criteria[id].score === 0);
  if (blocked.length && s.verdict !== "Blocked") errors.push(`verdict: ${blocked.join(", ")} scored 0, so the verdict is Blocked`);
  return errors;
}

/** A criterion without evidence counts 0 (RUBRIC.md §1.3). */
const points = (c: Criterion): number | null => (c.score === "n/a" ? null : c.evidence?.trim() ? c.score : 0);

export function render(s: Scorecard): Rendered {
  const bad = problems(s);
  if (bad.length) throw new Error(bad.join("; "));
  const dimensions: Record<string, number | null> = {};
  const rows: string[] = [];
  for (const [dim, ids] of Object.entries(DIMENSIONS)) {
    const scored = ids.map((id) => points(s.criteria[id])).filter((p): p is number => p !== null);
    dimensions[dim] = scored.length ? Math.round((scored.reduce((a, b) => a + b, 0) / (2 * scored.length)) * 10) : null;
    const reasons = ids.map((id) => {
      const c = s.criteria[id];
      const p = points(c);
      return c.score === "n/a" ? `${id} N/A ${c.evidence}` : `${id}=${p} ${c.evidence?.trim() || "no evidence"}`;
    });
    rows.push(`| ${dim} | ${dimensions[dim] ?? "N/A"} | ${reasons.join("; ").replaceAll("|", "\\|")} |`);
  }
  const applied = Object.values(dimensions).filter((d): d is number => d !== null);
  const overall = Math.round((applied.reduce((a, b) => a + b, 0) / applied.length) * 10) / 10;
  const short = s.sha.slice(0, 7);
  const list = (items: string[] | undefined, none: string) => (items?.length ? items.map((x, i) => `${i + 1}. ${x}`).join("\n") : none);
  const review = [
    `# Review: rubric v3: ${s.verdict}`,
    "",
    `Reviewed SHA \`${short}\` · risk class \`${s.risk_class}\` · reviewer \`${s.reviewer}\``,
    `Overall **${overall.toFixed(1)}** · CI \`${s.ci}\``,
    "",
    "| Dimension | Score | Reason (criterion and evidence) |",
    "|---|---|---|",
    ...rows,
    "",
    "## What can be deleted or simplified",
    list(s.subtraction, "Nothing found."),
    "",
    "## Refactoring and design suggestions",
    list(s.suggestions, "None."),
    "",
    "## Risks and conflicts with other PRs",
    s.risks?.length ? s.risks.map((r) => `- ${r}`).join("\n") : "- None found.",
    "",
  ].join("\n");
  const fixes = [
    `# Fixes and decisions: PR #${s.pr} at \`${short}\``,
    "",
    s.fixes.length ? s.fixes.map((f, i) => `${i + 1}. **${f.what}** (${f.criterion}): ${f.why}`).join("\n") : "None in this round.",
    "",
  ].join("\n");
  const comment = [
    `## Review: rubric v3: ${s.verdict}`,
    "",
    `Reviewed SHA \`${short}\` · risk class \`${s.risk_class}\` · overall **${overall.toFixed(1)}** · CI \`${s.ci}\` · reviewer \`${s.reviewer}\``,
    "",
    list(s.findings.slice(0, 3), "1. No finding."),
    "",
    "Full review: Artifacts tab → `Review` and `Fixes and decisions`.",
    "",
  ].join("\n");
  return { overall, dimensions, review, fixes, comment };
}

function main(argv: string[]): number {
  const i = argv.indexOf("--out");
  const file = argv.find((a, k) => !a.startsWith("--") && k !== i + 1);
  if (!file || i < 0 || !argv[i + 1]) {
    console.error("usage: review_render.ts <scorecard.json> --out <dir>");
    return 2;
  }
  try {
    const r = render(JSON.parse(readFileSync(file, "utf8")));
    const out = argv[i + 1];
    mkdirSync(out, { recursive: true });
    writeFileSync(join(out, "review.md"), r.review);
    writeFileSync(join(out, "fixes.md"), r.fixes);
    writeFileSync(join(out, "comment.md"), r.comment);
    console.log(`AH_REVIEW_RENDER ${JSON.stringify({ ok: true, overall: r.overall, out })}`);
    return 0;
  } catch (e) {
    console.error(`review_render: ${(e as Error).message}`);
    return 1;
  }
}

if (import.meta.main) process.exit(main(process.argv.slice(2)));
