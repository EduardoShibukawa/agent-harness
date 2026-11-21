import { execFileSync } from "node:child_process";

function runHkit(args: string[], payload: unknown): void {
  try {
    execFileSync("hkit", args, { input: JSON.stringify(payload), stdio: ["pipe", "pipe", "inherit"] });
  } catch (err: unknown) {
    const code = (err as { status?: number })?.status ?? 2;
    throw new Error(`hkit ${args.join(" ")} failed closed (exit ${code})`);
  }
}

export const HkitOpenCodePlugin = async ({ directory }: { directory: string }) => ({
  "tool.execute.before": async (input: { tool: string }, output: { args?: Record<string, unknown> }) => {
    runHkit(["hook", "pre", "--repo", directory], {
      tool_name: input.tool,
      tool_input: output.args ?? {},
    });
  },
  "tool.execute.after": async (input: { tool: string; error?: string }) => {
    runHkit(["hook", "post", "--repo", directory], {
      tool_name: input.tool,
      error: input.error ?? null,
    });
  },
  "session.idle": async () => {
    runHkit(["hook", "stop", "--repo", directory], {});
  },
});
