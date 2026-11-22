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

function runHkit(args: string[], payload: unknown): { block: boolean; reason?: string } {
  try {
    execFileSync("hkit", args, { input: JSON.stringify(payload), stdio: ["pipe", "pipe", "pipe"] });
    return { block: false };
  } catch (err: unknown) {
    const stderr = (err as { stderr?: Buffer })?.stderr?.toString("utf8")?.trim();
    return { block: true, reason: stderr || `hkit ${args.join(" ")} denied (exit 2)` };
  }
}

export default function hkitExtension(pi: {
  on: (event: string, handler: (ev: Record<string, unknown>) => unknown) => void;
}) {
  const root = findHarnessRoot(process.cwd());
  const hook = (phase: string, payload: unknown) => {
    if (!root) return { block: false };
    return runHkit(["hook", phase, "--repo", root, "--require-harness-yaml"], payload);
  };
  pi.on("tool_call", (ev) => {
    const res = hook("pre", { tool_name: ev.toolName, tool_input: ev.input ?? {} });
    return res.block ? { block: true, reason: res.reason } : undefined;
  });
  pi.on("tool_result", (ev) => {
    const res = hook("post", { tool_name: ev.toolName, is_error: Boolean(ev.isError), content: ev.content ?? null });
    return res.block ? { block: true, reason: res.reason } : undefined;
  });
  pi.on("agent_end", () => {
    const res = hook("stop", {});
    if (res.block) throw new Error(res.reason);
  });
}
