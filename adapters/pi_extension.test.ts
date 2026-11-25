/**
 * Contract tests for the Pi extension adapter (`adapters/pi_extension.ts`).
 * Run: bun test adapters/pi_extension.test.ts
 */
import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const TRACEPARENT = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";

let tmp: string;
let jsonl: string;
let spyHkit: string;
let logPath: string;
let prevEnv: Record<string, string | undefined>;

beforeAll(() => {
  tmp = mkdtempSync(join(tmpdir(), "pi-extension-test-"));
  jsonl = join(tmp, "pi-trace.jsonl");
  logPath = join(tmp, "pi-hook-calls.jsonl");
  spyHkit = join(tmp, "hkit");
  writeFileSync(
    spyHkit,
    [
      "#!/bin/sh",
      `input=$(cat)`,
      `printf '%s\\n' "$input" >> "${logPath}"`,
      `case "$input" in`,
      `  *deny_me*) echo "denied by policy" >&2; exit 2;;`,
      `  *emit_hint*) echo '{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"PI HINT"}}'; exit 0;;`,
      `  *) exit 0;;`,
      `esac`,
    ].join("\n") + "\n",
  );
  chmodSync(spyHkit, 0o755);
  prevEnv = {
    HKIT_BIN: process.env.HKIT_BIN,
    HKIT_OTEL_JSONL: process.env.HKIT_OTEL_JSONL,
    TRACEPARENT: process.env.TRACEPARENT,
    ORCA_RUN_ID: process.env.ORCA_RUN_ID,
    OTEL_EXPORTER_OTLP_TRACES_ENDPOINT: process.env.OTEL_EXPORTER_OTLP_TRACES_ENDPOINT,
  };
  process.env.HKIT_BIN = spyHkit;
  process.env.HKIT_OTEL_JSONL = jsonl;
  process.env.TRACEPARENT = TRACEPARENT;
  process.env.ORCA_RUN_ID = "pi-test-run";
  process.env.OTEL_EXPORTER_OTLP_TRACES_ENDPOINT = "http://127.0.0.1:9/unreachable";
});

afterAll(() => {
  for (const [k, v] of Object.entries(prevEnv)) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
  rmSync(tmp, { recursive: true, force: true });
});

async function loadPi() {
  const mod = await import(`./pi_extension.ts?ts=${Date.now()}-${Math.random()}`);
  const handlers = new Map<string, (ev: Record<string, unknown>) => unknown>();
  const prevCwd = process.cwd();
  process.chdir(join(import.meta.dirname, ".."));
  try {
    mod.default({
      on: (event: string, fn: (ev: Record<string, unknown>) => unknown) => {
        handlers.set(event, fn);
      },
    });
  } finally {
    process.chdir(prevCwd);
  }
  return handlers;
}

describe("hkit Pi extension", () => {
  it("preserves string ev.content when appending additionalContext and forwards session_id", async () => {
    const handlers = await loadPi();
    const onCall = handlers.get("tool_call")!;
    const onResult = handlers.get("tool_result")!;
    const onEnd = handlers.get("agent_end")!;

    expect(onCall({ toolName: "read", input: { path: "src/a.ts", offset: 0 } })).toBeUndefined();
    const readRes = onResult({ toolName: "read", input: { path: "src/a.ts", offset: 0 }, content: "plain text" });
    expect(readRes).toBeUndefined();

    expect(onCall({ toolName: "read", input: { path: "src/a.ts", limit: 20 } })).toBeUndefined();
    onResult({ toolName: "read", input: { path: "src/a.ts", limit: 20 }, content: "range text" });

    expect(onCall({ toolName: "edit", input: { path: "src/a.ts" } })).toBeUndefined();
    const strRes = onResult({
      toolName: "edit",
      sessionId: "pi_sess_1",
      input: { path: "src/a.ts" },
      content: "emit_hint original string output",
    }) as { content?: { type: string; text: string }[] };
    expect(strRes.content).toEqual([
      { type: "text", text: "emit_hint original string output" },
      { type: "text", text: "PI HINT" },
    ]);

    expect(onCall({ toolName: "grep", input: { pattern: "emit_hint" } })).toBeUndefined();
    const arrRes = onResult({
      toolName: "grep",
      session_id: "pi_sess_2",
      input: { pattern: "emit_hint" },
      content: [{ type: "text", text: "emit_hint array match" }],
    }) as { content?: { type: string; text: string }[] };
    expect(arrRes.content).toEqual([
      { type: "text", text: "emit_hint array match" },
      { type: "text", text: "PI HINT" },
    ]);

    onEnd({});

    const posted = readFileSync(logPath, "utf8")
      .trim()
      .split("\n")
      .map((l) => JSON.parse(l) as Record<string, unknown>);
    const editPost = posted.find((p) => p.session_id === "pi_sess_1");
    expect(editPost?.tool_response).toContain("emit_hint original string output");
    const grepPost = posted.find((p) => p.session_id === "pi_sess_2");
    expect(grepPost?.tool_response).toContain("emit_hint array match");

    const lines = readFileSync(jsonl, "utf8").trim().split("\n");
    const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans as {
      name: string;
      attributes: { key: string; value: Record<string, string> }[];
    }[];
    const attr = (s: (typeof spans)[number], key: string) => s.attributes.find((a) => a.key === key)?.value.stringValue;
    const tools = spans.filter((s) => s.name === "tool.call");
    expect(tools.length).toBe(4);
    expect(attr(tools[0], "hkit.read_mode")).toBe("full");
    expect(attr(tools[0], "hkit.hint_claimed")).toBe("false");
    expect(attr(tools[0], "hkit.hint_delivered")).toBe("false");
    expect(attr(tools[1], "hkit.read_mode")).toBe("range");
    expect(attr(tools[2], "hkit.hint_claimed")).toBe("true");
    expect(attr(tools[2], "hkit.hint_delivered")).toBe("true");
    expect(attr(tools[3], "hkit.hint_claimed")).toBe("true");
    expect(attr(tools[3], "hkit.hint_delivered")).toBe("true");
  });

  it("blocks denied pre-tool calls via HKIT_BIN", async () => {
    const handlers = await loadPi();
    const res = handlers.get("tool_call")!({ toolName: "bash", input: { command: "deny_me" } }) as {
      block?: boolean;
      reason?: string;
    };
    expect(res.block).toBe(true);
    expect(res.reason).toContain("denied by policy");
  });
});
