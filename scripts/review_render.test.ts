/**
 * One scorecard, three outputs (AH-I007-S02, AC-4).
 *
 * Run: bun test scripts/review_render.test.ts
 */
import { expect, test } from "bun:test";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { type Scorecard, render } from "./review_render";

const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const SCRIPT = join(ROOT, "scripts/review_render.ts");
const CARD = join(ROOT, "tests/fixtures/pr_artifacts/scorecard.json");
const TIMEOUT = 60_000;
const card = (): Scorecard => JSON.parse(readFileSync(CARD, "utf8"));

function cli(s: Scorecard): { code: number; out: string; err: string; dir: string } {
  const dir = mkdtempSync(join(tmpdir(), "review-render-"));
  writeFileSync(join(dir, "card.json"), JSON.stringify(s));
  const p = Bun.spawnSync(["bun", SCRIPT, join(dir, "card.json"), "--out", join(dir, "out")], { stdout: "pipe", stderr: "pipe" });
  return { code: p.exitCode ?? -1, out: p.stdout.toString(), err: p.stderr.toString(), dir: join(dir, "out") };
}

test("AH-I007-S02:AC-4 the comment, review.md and fixes.md agree with the scorecard; a missing criterion fails", () => {
  const s = card();
  const r = cli(s);
  expect(r.code).toBe(0);
  const [review, fixes, comment] = ["review.md", "fixes.md", "comment.md"].map((f) => readFileSync(join(r.dir, f), "utf8"));
  const short = s.sha.slice(0, 7);
  // Scope 10, Architecture 8 (PA2 N/A), Design 10, Tests 9, Anti-slop 9, Security 10, Docs 10, Agents 8 -> 9.3
  const { overall, dimensions } = render(s);
  expect(dimensions).toEqual({ Scope: 10, Architecture: 8, Design: 10, Tests: 9, "Anti-slop": 9, Security: 10, Docs: 10, Agents: 8 });
  expect(overall).toBe(9.3);
  for (const text of [review, comment]) {
    expect(text).toContain("rubric v3: Ready to merge");
    expect(text).toContain(`Reviewed SHA \`${short}\``);
    expect(text).toContain("**9.3**");
  }
  expect(fixes).toStartWith(`# Fixes and decisions: PR #81 at \`${short}\``);
  expect(fixes).toContain("**Pinned actions by SHA** (PD4): a tag can move");
  expect(review).toContain("| Architecture | 8 | PA1=2 ");
  expect(review).toContain("PA2 N/A no new doc");
  // The comment keeps the top three findings only and points to the artifacts.
  expect(comment).toContain("3. PS3:");
  expect(comment).not.toContain("PAI2: fourth finding");
  expect(comment).toContain("Artifacts tab → `Review` and `Fixes and decisions`");

  const missing = card();
  delete missing.criteria.PT3;
  const bad = cli(missing);
  expect(bad.code).toBe(1);
  expect(bad.err).toContain("criterion missing: PT3");
  // A blocking 0 with a non-Blocked verdict, and a criterion without evidence counting 0.
  const blocked = card();
  blocked.criteria.SG1 = { score: 0, evidence: "a token in ci.yml:3" };
  expect(cli(blocked).err).toContain("SG1 scored 0, so the verdict is Blocked");
  const silent = card();
  silent.criteria.E1 = { score: 2, evidence: "" };
  expect(render(silent).review).toContain("E1=0 no evidence");
}, TIMEOUT);
