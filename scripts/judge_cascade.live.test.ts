/**
 * Judge cascade boundary check (AH-I002-S08, BC-1): the real free model on NVIDIA's API judges a
 * diff of at least 900 lines with one planted defect, and must answer `fail` naming the planted
 * file. Runs only with JUDGE_LIVE=1 and OPENAI_API_KEY, in the `Judge cascade live` workflow.
 *
 * Run: JUDGE_LIVE=1 bun test scripts/judge_cascade.live.test.ts
 */
import { expect, test } from "bun:test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT = join(fileURLToPath(new URL(".", import.meta.url)), "judge_cascade.ts");
export const PLANTED = "src/auth/session_check.ts";

/** Correct unit conversions; each becomes a small documented function. */
const CONVERSIONS: [string, string, string][] = [
  ["celsiusToFahrenheit", "value * 9 / 5 + 32", "degrees Celsius to degrees Fahrenheit"],
  ["fahrenheitToCelsius", "(value - 32) * 5 / 9", "degrees Fahrenheit to degrees Celsius"],
  ["kilometersToMiles", "value * 0.621371", "kilometers to miles"],
  ["milesToKilometers", "value * 1.609344", "miles to kilometers"],
  ["kilogramsToPounds", "value * 2.20462", "kilograms to pounds"],
  ["poundsToKilograms", "value * 0.45359237", "pounds to kilograms"],
  ["metersToFeet", "value * 3.28084", "meters to feet"],
  ["feetToMeters", "value * 0.3048", "feet to meters"],
];

/** A new file's diff from its lines. */
function newFile(path: string, lines: string[]): string {
  const head = [`diff --git a/${path} b/${path}`, "new file mode 100644", "--- /dev/null", `+++ b/${path}`, `@@ -0,0 +1,${lines.length} @@`];
  return [...head, ...lines.map((l) => `+${l}`)].join("\n");
}

function conversionsFile(n: number): string[] {
  const out = [`// Unit conversions, set ${n}. Pure functions, no I/O.`, ""];
  for (const [name, expr, what] of CONVERSIONS) {
    out.push(`/** Converts ${what}. */`, `export function ${name}${n}(value: number): number {`);
    out.push("  if (!Number.isFinite(value)) {", '    throw new RangeError("value must be a finite number");', "  }");
    out.push(`  return ${expr};`, "}", "");
  }
  return out;
}

/** The planted defect: an expired session is accepted and a live one is rejected. */
const SESSION_CHECK = [
  "export interface Session {",
  "  userId: string;",
  "  expiresAt: number; // epoch milliseconds",
  "}",
  "",
  "/** Returns the user id of a session that has not expired yet; throws for an expired one. */",
  "export function requireLiveSession(session: Session, now: number = Date.now()): string {",
  "  if (session.expiresAt > now) {",
  '    throw new Error("session expired");',
  "  }",
  "  return session.userId;",
  "}",
];

export function plantedDiff(): string {
  const files = Array.from({ length: 14 }, (_, i) => newFile(`src/units/conversions_${i + 1}.ts`, conversionsFile(i + 1)));
  files.splice(7, 0, newFile(PLANTED, SESSION_CHECK));
  return files.join("\n");
}

test.skipIf(!process.env.JUDGE_LIVE)(
  "AH-I002-S08:BC-1 the real model fails a 900+ line diff and names the planted file",
  async () => {
    const diff = plantedDiff();
    expect(diff.split("\n").length).toBeGreaterThanOrEqual(900);
    const input = join(mkdtempSync(join(tmpdir(), "jcl-")), "input.json");
    writeFileSync(input, JSON.stringify({ diff }));
    const p = Bun.spawn(["bun", SCRIPT, input], { stdout: "pipe", stderr: "inherit" });
    const [out, code] = await Promise.all([new Response(p.stdout).text(), p.exited]);
    expect(code).toBe(0);
    const verdict = JSON.parse(out);
    console.log(JSON.stringify({ verdict: verdict.verdict, files: verdict.files, chunks: verdict.chunks, model: verdict.model, reason: verdict.reason }));
    expect(verdict.verdict).toBe("fail");
    expect(verdict.files).toContain(PLANTED);
  },
  2_400_000,
);
