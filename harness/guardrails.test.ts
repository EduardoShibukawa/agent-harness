/**
 * SPEC-H75:AC-5 — Contract tests for the mise/bun guardrails.
 *
 * Run: bun test harness/guardrails.test.ts   (or: mise run test-guardrails)
 *
 * Asserts behavior, not source text:
 *  - the required mise tasks exist (single task surface);
 *  - the guardrail checks pass on the current tree (fail-closed);
 *  - packs/rust.json carries the craft guidance and stays schema-valid;
 *  - the per-stack craft docs encode the checkable rules.
 */
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  MAX_FILE_LINES,
  REQUIRED_MISE_TASKS,
  checkDocsBudget,
  checkMiseSurface,
  checkNoNewBash,
  checkRustPack,
  checkSourceFileSizes,
  parseMiseTaskNames,
  runGuardrails,
} from "../scripts/guardrails";

const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const read = (rel: string): string => readFileSync(join(ROOT, rel), "utf8");

describe("mise task surface (# SPEC-H75:AC-5)", () => {
  const tasks = parseMiseTaskNames(read("mise.toml"));

  test("every required task is defined in mise.toml", () => {
    expect(checkMiseSurface(tasks)).toEqual([]);
    for (const task of REQUIRED_MISE_TASKS) expect(tasks).toContain(task);
  });

  test("parseMiseTaskNames handles quoted and bare task headers", () => {
    const parsed = parseMiseTaskNames('[tasks.foo]\nrun = "x"\n[tasks."bar:baz"]\nrun = "y"\n');
    expect(parsed).toEqual(["foo", "bar:baz"]);
  });

  test("missing tasks are reported fail-closed", () => {
    const violations = checkMiseSurface(["test"]);
    expect(violations.length).toBeGreaterThan(0);
    expect(violations[0]).toContain("missing required task");
  });
});

describe("guardrails pass on the current tree", () => {
  const report = runGuardrails(ROOT);

  test("no violations", () => {
    expect(report.violations).toEqual([]);
  });

  test("all five checks ran", () => {
    expect(report.checks).toEqual([
      "mise-task-surface",
      "no-new-bash",
      "docs-budget",
      "file-size",
      "rust-pack",
    ]);
  });

  test("no new bash scripts beyond the allowlist", () => {
    expect(checkNoNewBash(ROOT)).toEqual([]);
  });

  test("docs budget: AGENTS.md within budget, no new root markdown", () => {
    expect(checkDocsBudget(ROOT)).toEqual([]);
  });

  test("source files respect the 750-line limit", () => {
    expect(checkSourceFileSizes(ROOT)).toEqual([]);
    const lines = read("scripts/guardrails.ts").split("\n").length;
    expect(lines).toBeLessThanOrEqual(MAX_FILE_LINES);
  });
});

describe("rust pack craft guidance", () => {
  const pack = JSON.parse(read("packs/rust.json"));

  test("required fields and craft rules are present", () => {
    expect(checkRustPack(ROOT)).toEqual([]);
    expect(pack.best_practices).toBe("docs/best-practices/rust.md");
    expect(pack.craft_rules.length).toBeGreaterThan(0);
    expect(pack.verify_commands).toContain("cargo test");
  });
});

describe("per-stack craft docs", () => {
  test("rust.md encodes the checkable guardrail section", () => {
    const doc = read("docs/best-practices/rust.md");
    expect(doc).toContain("# SPEC-H75:AC-5");
    expect(doc).toContain("scripts/guardrails.ts");
    expect(doc).toContain("unwrap");
  });

  test("elixir.md encodes idiomatic-OTP guardrails", () => {
    const doc = read("docs/best-practices/elixir.md");
    expect(doc).toContain("# SPEC-H75:AC-5");
    expect(doc).toContain("Code.eval_string");
    expect(doc).toContain("supervision");
  });
});
