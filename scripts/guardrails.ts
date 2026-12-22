/**
 * SPEC-H75:AC-5 — Deterministic repo guardrails for the mise/bun surface.
 *
 * Run: `bun scripts/guardrails.ts` (exposed as `mise run guardrails`).
 * No network, no shell: pure filesystem reads, fail-closed (exit 1 on any violation).
 *
 * Checks:
 *  1. mise task surface — required tasks exist in `mise.toml` (single surface);
 *  2. no new bash scripts — `.sh` files only in the grandfathered allowlist;
 *  3. docs budget — `AGENTS.md` <= 80 lines, no new root-level `.md` files;
 *  4. file size — source files <= 750 lines (test files excluded);
 *  5. rust pack — `packs/rust.json` keeps required fields plus craft guidance.
 */
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

export const MAX_FILE_LINES = 750;
export const MAX_AGENTS_LINES = 80;

/** Tasks that must exist in mise.toml; the mise surface is the only entry point. */
export const REQUIRED_MISE_TASKS = [
  "test",
  "test-all",
  "test-catalogs",
  "test-adapters",
  "test-harness",
  "test-data-ml",
  "lint",
  "guardrails",
];

/** Grandfathered `.sh` files; every new script must be TypeScript on bun. */
export const BASH_ALLOWLIST = ["install.sh", "scripts/agent.sh"];

/** Root-level markdown grandfathered by convention rule 10 (no new ones). */
export const ROOT_MD_ALLOWLIST = [
  "README.md",
  "AGENTS.md",
  "CLAUDE.md",
  "ARCHITECTURE.md",
  "CONVENTIONS.md",
  "VISION_AND_MVP.md",
  "PLAN_MASTER.md",
];

const SKIP_DIRS = new Set([
  ".git",
  "node_modules",
  "target",
  ".venv",
  "__pycache__",
  ".storage",
  ".pytest_cache",
  ".harness",
]);

const SOURCE_EXTS = new Set([".rs", ".ts", ".tsx", ".js", ".py"]);

const REPO_ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..");

function isTestPath(rel: string): boolean {
  return (
    /(^|\/)(tests?|fixtures|golden|queries)(\/|$)/.test(rel) ||
    /_tests?\.(rs|ts|py|js)$/.test(rel) ||
    /(^|\/)test_[^/]+\.(py|ts|js)$/.test(rel) ||
    /\.(test|spec)\.(ts|tsx|js)$/.test(rel)
  );
}

function walk(root: string, onFile: (rel: string) => void): void {
  const visit = (dir: string): void => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (entry.name.startsWith(".") && entry.name !== ".github") continue;
      if (SKIP_DIRS.has(entry.name)) continue;
      const abs = join(dir, entry.name);
      if (entry.isDirectory()) {
        visit(abs);
      } else if (entry.isFile()) {
        onFile(relative(root, abs));
      }
    }
  };
  visit(root);
}

function countLines(text: string): number {
  return text.length === 0 ? 0 : text.split("\n").length - (text.endsWith("\n") ? 1 : 0);
}

/** Extract task names from `[tasks.x]` / `[tasks."x"]` headers. */
export function parseMiseTaskNames(text: string): string[] {
  const names: string[] = [];
  const re = /^\[tasks\.(?:"([^"]+)"|([A-Za-z0-9_:.-]+))\]/gm;
  for (const m of text.matchAll(re)) names.push(m[1] ?? m[2]);
  return names;
}

export function checkMiseSurface(tasks: string[]): string[] {
  const missing = REQUIRED_MISE_TASKS.filter((t) => !tasks.includes(t));
  return missing.map((t) => `mise.toml is missing required task [tasks.${t}]`);
}

export function checkNoNewBash(root: string): string[] {
  const violations: string[] = [];
  walk(root, (rel) => {
    if (!rel.endsWith(".sh")) return;
    if (BASH_ALLOWLIST.includes(rel)) return;
    // Test fixtures are data, not scripts.
    if (rel.includes("/tests/fixtures/") || rel.includes("/test/fixtures/")) return;
    violations.push(`new bash script not allowed (use TypeScript on bun): ${rel}`);
  });
  return violations;
}

export function checkDocsBudget(root: string): string[] {
  const violations: string[] = [];
  const agentsPath = join(root, "AGENTS.md");
  if (existsSync(agentsPath)) {
    const lines = countLines(readFileSync(agentsPath, "utf8"));
    if (lines > MAX_AGENTS_LINES) {
      violations.push(`AGENTS.md has ${lines} lines (budget ${MAX_AGENTS_LINES})`);
    }
  }
  for (const entry of readdirSync(root, { withFileTypes: true })) {
    if (!entry.isFile() || !entry.name.endsWith(".md")) continue;
    if (!ROOT_MD_ALLOWLIST.includes(entry.name)) {
      violations.push(`new root-level markdown not allowed: ${entry.name}`);
    }
  }
  return violations;
}

export function checkSourceFileSizes(root: string): string[] {
  const violations: string[] = [];
  walk(root, (rel) => {
    const ext = rel.slice(rel.lastIndexOf("."));
    if (!SOURCE_EXTS.has(ext) || isTestPath(rel)) return;
    const lines = countLines(readFileSync(join(root, rel), "utf8"));
    if (lines > MAX_FILE_LINES) {
      violations.push(`${rel} has ${lines} lines (limit ${MAX_FILE_LINES})`);
    }
  });
  return violations;
}

export function checkRustPack(root: string): string[] {
  const violations: string[] = [];
  const packPath = join(root, "packs", "rust.json");
  if (!existsSync(packPath)) return ["packs/rust.json is missing"];
  let pack: Record<string, unknown>;
  try {
    pack = JSON.parse(readFileSync(packPath, "utf8"));
  } catch {
    return ["packs/rust.json is not valid JSON"];
  }
  for (const field of ["language", "extensions", "verify_commands", "symbol_prefixes", "suppression_markers"]) {
    const value = pack[field];
    const ok =
      (typeof value === "string" && value.trim().length > 0) ||
      (Array.isArray(value) && value.length > 0);
    if (!ok) violations.push(`packs/rust.json: required field '${field}' missing or empty`);
  }
  if (pack["best_practices"] !== "docs/best-practices/rust.md") {
    violations.push("packs/rust.json: best_practices must point at docs/best-practices/rust.md");
  } else if (!existsSync(join(root, "docs/best-practices/rust.md"))) {
    violations.push("packs/rust.json: best_practices target does not exist");
  }
  const rules = pack["craft_rules"];
  if (!Array.isArray(rules) || rules.length === 0 || rules.some((r) => typeof r !== "string" || !r.trim())) {
    violations.push("packs/rust.json: craft_rules must be a non-empty array of strings");
  }
  return violations;
}

export interface GuardrailReport {
  violations: string[];
  checks: string[];
}

export function runGuardrails(root: string = REPO_ROOT): GuardrailReport {
  const checks: string[] = [];
  const violations: string[] = [];
  const misePath = join(root, "mise.toml");
  if (!existsSync(misePath)) {
    return { violations: ["mise.toml is missing"], checks };
  }
  const miseText = readFileSync(misePath, "utf8");
  violations.push(...checkMiseSurface(parseMiseTaskNames(miseText)));
  checks.push("mise-task-surface");

  violations.push(...checkNoNewBash(root));
  checks.push("no-new-bash");

  violations.push(...checkDocsBudget(root));
  checks.push("docs-budget");

  violations.push(...checkSourceFileSizes(root));
  checks.push("file-size");

  violations.push(...checkRustPack(root));
  checks.push("rust-pack");

  return { violations, checks };
}

function main(): void {
  const report = runGuardrails();
  if (report.violations.length > 0) {
    for (const v of report.violations) console.error(`GUARDRAIL FAIL: ${v}`);
    console.error(`guardrails: ${report.violations.length} violation(s) across ${report.checks.length} checks`);
    process.exit(1);
  }
  console.log(`guardrails: PASS (${report.checks.length} checks: ${report.checks.join(", ")})`);
  process.exit(0);
}

if (import.meta.main) main();
