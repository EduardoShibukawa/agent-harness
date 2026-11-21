import { execFileSync } from "node:child_process";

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
  pi.on("tool_call", (ev) => {
    const res = runHkit(["hook", "pre"], { tool_name: ev.toolName, tool_input: ev.input ?? {} });
    return res.block ? { block: true, reason: res.reason } : undefined;
  });
  pi.on("tool_result", (ev) => {
    const res = runHkit(["hook", "post"], {
      tool_name: ev.toolName,
      is_error: Boolean(ev.isError),
      content: ev.content ?? null,
    });
    return res.block ? { block: true, reason: res.reason } : undefined;
  });
  pi.on("agent_end", () => {
    const res = runHkit(["hook", "stop"], {});
    if (res.block) throw new Error(res.reason);
  });
}
