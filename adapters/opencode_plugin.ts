import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";

/** Walk parent dirs to the nearest `harness.yaml`, stopping at the git root. */
function findHarnessRoot(start: string): string | null {
  let dir = start;
  while (true) {
    if (existsSync(join(dir, "harness.yaml"))) return dir;
    if (existsSync(join(dir, ".git"))) return null;
    const parent = dirname(dir);
    if (parent === dir) return null;
    dir = parent;
  }
}

function runHkit(args: string[], payload: unknown): void {
  try {
    execFileSync("hkit", args, { input: JSON.stringify(payload), stdio: ["pipe", "pipe", "inherit"] });
  } catch (err: unknown) {
    const code = (err as { status?: number })?.status ?? 2;
    throw new Error(`hkit ${args.join(" ")} failed closed (exit ${code})`);
  }
}

export const HkitOpenCodePlugin = async ({ directory }: { directory: string }) => {
  const root = findHarnessRoot(directory);
  const hook = (phase: string, payload: unknown): void => {
    if (!root) return;
    runHkit(["hook", phase, "--repo", directory, "--require-harness-yaml"], payload);
  };
  return {
    "tool.execute.before": async (input: { tool: string }, output: { args?: Record<string, unknown> }) => {
      hook("pre", { tool_name: input.tool, tool_input: output.args ?? {} });
    },
    "tool.execute.after": async (input: { tool: string; error?: string }) => {
      hook("post", { tool_name: input.tool, error: input.error ?? null });
    },
    "session.idle": async () => {
      hook("stop", {});
    },
  };
};
