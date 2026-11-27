/**
 * Contract tests for the opencode adapter's OTel instrumentation (WS3a).
 * Runs the plugin against a fake `hkit` binary and a temp HKIT_OTEL_JSONL file;
 * asserts the OTLP/JSON payload shape that `hkit run end` and `harness/eval.py`
 * consume. Run: bun test adapters/opencode_plugin.test.ts
 */
import { describe, it, expect, beforeAll, afterAll, beforeEach } from "bun:test";
import { mkdtempSync, readFileSync, writeFileSync, chmodSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const REPO_ROOT = join(import.meta.dirname, "..");
const TRACEPARENT = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";

let tmp: string;
let jsonl: string;
let fakeHkit: string;

beforeAll(() => {
  tmp = mkdtempSync(join(tmpdir(), "opencode-plugin-test-"));
  jsonl = join(tmp, "trace.jsonl");
  fakeHkit = join(tmp, "hkit");
  writeFileSync(fakeHkit, '#!/bin/sh\ninput=$(cat)\ncase "$input" in *deny_me*) echo "denied by policy" >&2; exit 2;; *) exit 0;; esac\n');
  chmodSync(fakeHkit, 0o755);
  process.env.HKIT_BIN = fakeHkit;
  process.env.HKIT_OTEL_JSONL = jsonl;
  process.env.TRACEPARENT = TRACEPARENT;
  process.env.TRACESTATE = "orcarun=test-run,orcawt=test-wt,orcaagent=opencode";
  process.env.ORCA_AGENT = "opencode";
  process.env.ORCA_RUN_ID = "test-run";
  process.env.OTEL_EXPORTER_OTLP_TRACES_ENDPOINT = "http://127.0.0.1:9/unreachable";
});
afterAll(() => { rmSync(tmp, { recursive: true, force: true }); });
// Each test owns a fresh plugin load; clear the process-wide load-once marker.
beforeEach(() => { delete (globalThis as Record<string, unknown>).__hkitOpenCodeLoaded; });

type PluginFactory = (ctx: { directory: string }) => Promise<Record<string, (input: never, output?: never) => unknown>>;
async function loadPlugin(): Promise<PluginFactory> {
  const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
  expect(mod.default.id).toBe("hkit.opencode");
  expect(typeof mod.default.server).toBe("function");
  expect(typeof mod.default.setup).toBe("function");
  return mod.default.server as PluginFactory;
}

describe("hkit OpenCode plugin", () => {
  it("default export is a valid OpenCode plugin definition", async () => {
    const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
    expect(typeof mod.default).toBe("object");
    expect(mod.default.id).toBe("hkit.opencode");
    expect(typeof mod.default.server).toBe("function");
  });

  it("exports only the root span; tool.call spans are owned by Rust hooks", async () => {
    const factory = await loadPlugin();
    const plugin = await factory({ directory: REPO_ROOT });
    await plugin["tool.execute.before"]({ tool: "bash", callID: "c1" } as never, { args: { command: "ls" } } as never);
    await plugin["tool.execute.after"]({ tool: "bash", callID: "c1" } as never, undefined as never);
    await plugin["session.idle"]({} as never, undefined as never);
    const lines = readFileSync(jsonl, "utf8").trim().split("\n");
    expect(lines.length).toBe(1);
    const spans = JSON.parse(lines[0]).resourceSpans[0].scopeSpans[0].spans;
    expect(spans.map((s: { name: string }) => s.name)).toEqual(["agent.task"]);
    expect(spans[0].traceId).toBe("4bf92f3577b34da6a3ce929d0e0e4736");
    expect(spans[0].parentSpanId).toBe("00f067aa0ba902b7");
  });

  it("deny decision from the hkit hook is propagated to the caller", async () => {
    const factory = await loadPlugin();
    const plugin = await factory({ directory: REPO_ROOT });
    const res = (await plugin["tool.execute.before"](
      { tool: "bash", callID: "deny_call" } as never,
      { args: { command: "deny_me" } } as never,
    )) as { block?: boolean; reason?: string } | undefined;
    expect(res?.block).toBe(true);
    expect(res?.reason ?? "").toMatch(/denied by policy/);
    await plugin["session.idle"]({} as never, undefined as never);
    const lines = readFileSync(jsonl, "utf8").trim().split("\n");
    const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans;
    expect(spans.some((s: { name: string }) => s.name === "tool.call")).toBe(false);
  });

  it("missing TRACEPARENT + ORCA_AGENT_SESSION_ID seeds env via hkit run wrap", async () => {
    const runsDir = join(tmp, "runs");
    writeFileSync(
      fakeHkit,
      `#!/bin/sh\ncat >/dev/null\nout=${runsDir}/wrap_test-sess\nmkdir -p "$out"\ncat > "$out/meta.json" <<'EOF'\n{"run_id":"wrap_test-sess","trace_id":"${"a".repeat(32)}","agent":"opencode","worktree":".","session_id":"test-sess","traceparent":"${TRACEPARENT}","tracestate":"orcaagent=opencode"}\nEOF\n echo "run_id=wrap_test-sess trace_id=${"a".repeat(32)} output=$out exit=0"\n`,
    );
    chmodSync(fakeHkit, 0o755);
    delete process.env.TRACEPARENT;
    delete process.env.TRACESTATE;
    delete process.env.ORCA_RUN_ID;
    process.env.ORCA_AGENT_SESSION_ID = "test-sess";
    try {
      const factory = await loadPlugin();
      const plugin = await factory({ directory: REPO_ROOT });
      expect(process.env.TRACEPARENT).toBe(TRACEPARENT);
      expect(process.env.ORCA_RUN_ID).toBe("wrap_test-sess");
      expect(process.env.HKIT_OTEL_JSONL ?? "").toMatch(/wrap_test-sess\/trace\.otlp\.json$/);
      await plugin["tool.execute.before"]({ tool: "bash" } as never, { args: {} } as never);
      await plugin["session.idle"]({} as never, undefined as never);
      const lines = readFileSync(jsonl, "utf8").trim().split("\n");
      const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans;
      const root = spans.find((s: { name: string }) => s.name === "agent.task");
      expect(root.traceId).toBe("4bf92f3577b34da6a3ce929d0e0e4736");
      expect(root.parentSpanId).toBe("00f067aa0ba902b7");
    } finally {
      process.env.TRACEPARENT = TRACEPARENT;
      process.env.TRACESTATE = "orcarun=test-run,orcawt=test-wt,orcaagent=opencode";
      process.env.ORCA_RUN_ID = "test-run";
      delete process.env.ORCA_AGENT_SESSION_ID;
      process.env.HKIT_OTEL_JSONL = jsonl;
    }
  });

  it("malformed TRACEPARENT does not break the plugin (fresh trace ids)", async () => {
    process.env.TRACEPARENT = "garbage";
    const factory = await loadPlugin();
    const plugin = await factory({ directory: REPO_ROOT });
    await plugin["tool.execute.before"]({ tool: "bash" } as never, { args: {} } as never);
    await plugin["session.idle"]({} as never, undefined as never);
    const lines = readFileSync(jsonl, "utf8").trim().split("\n");
    const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans;
    expect(spans[0].traceId).toMatch(/^[0-9a-f]{32}$/);
    process.env.TRACEPARENT = TRACEPARENT;
  });

  it("assistant message.updated events emit llm.call spans with token attrs", async () => {
    const factory = await loadPlugin();
    const plugin = await factory({ directory: REPO_ROOT });
    await plugin.event({
      event: {
        type: "message.updated",
        properties: { info: { id: "msg_1", role: "assistant", modelID: "glm-5.3", tokens: { input: 100, output: 20 } } },
      },
    } as never);
    await plugin.event({
      event: {
        type: "message.updated",
        properties: { info: { id: "msg_1", role: "assistant", modelID: "glm-5.3", tokens: { input: 150, output: 60 } } },
      },
    } as never);
    await plugin.event({
      event: { type: "message.updated", properties: { info: { id: "msg_u", role: "user", tokens: { input: 5, output: 0 } } } },
    } as never);
    await plugin.event({ event: { type: "message.updated", properties: { info: { id: "msg_x", role: "assistant" } } } } as never);
    await plugin["session.idle"]({} as never, undefined as never);
    const lines = readFileSync(jsonl, "utf8").trim().split("\n");
    const payload = JSON.parse(lines[lines.length - 1]);
    const spans = payload.resourceSpans[0].scopeSpans[0].spans;
    const llm = spans.filter((s: { name: string }) => s.name === "llm.call");
    expect(llm.length).toBe(1); // one llm.call span per assistant message
    const attr = (s: { attributes: { key: string; value: Record<string, string> }[] }, key: string) =>
      s.attributes.find((a) => a.key === key)?.value;
    const root = spans.find((s: { name: string }) => s.name === "agent.task");
    expect(llm[0].traceId).toBe(root.traceId); // parented into the run trace
    expect(llm[0].parentSpanId).toBe(root.spanId);
    expect(attr(llm[0], "gen_ai.usage.input_tokens").intValue).toBe("150"); // tokens refreshed by the last update
    expect(attr(llm[0], "gen_ai.usage.output_tokens").intValue).toBe("60");
    expect(attr(llm[0], "gen_ai.request.model").stringValue).toBe("glm-5.3");
    expect(attr(llm[0], "gen_ai.system").stringValue).toBe("openai");
    expect(attr(llm[0], "gen_ai.operation.name").stringValue).toBe("chat");
    const raw = JSON.stringify(payload);
    expect(raw.includes("msg_u") || raw.includes("msg_x")).toBeFalsy();
  });

  it("agent.task span normalizes identity (orca.agent + gen_ai.system)", async () => {
    process.env.ORCA_AGENT = "centai";
    try {
      const factory = await loadPlugin();
      const plugin = await factory({ directory: REPO_ROOT });
      await plugin["tool.execute.before"]({ tool: "bash" } as never, { args: {} } as never);
      await plugin["tool.execute.after"]({ tool: "bash", error: "boom" } as never, undefined as never);
      await plugin["session.idle"]({} as never, undefined as never);
      const lines = readFileSync(jsonl, "utf8").trim().split("\n");
      const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans;
      const attr = (s: { attributes: { key: string; value: Record<string, string> }[] }, key: string) =>
        s.attributes.find((a) => a.key === key)?.value.stringValue;
      const root = spans.find((s: { name: string }) => s.name === "agent.task");
      expect(attr(root, "orca.agent")).toBe("centai");
      expect(attr(root, "gen_ai.system")).toBe("centai"); // gen_ai.system follows the agent identity
      expect((root as { status?: { code?: number } }).status?.code).toBe(1);
      expect(spans.some((s: { name: string }) => s.name === "tool.call")).toBe(false);
    } finally {
      process.env.ORCA_AGENT = "opencode";
    }
  });

  it("forwards tool_input with filePath from tool.execute.before to post hook", async () => {
    const logPath = join(tmp, "hook_calls.jsonl");
    const spyHkit = join(tmp, "hkit-spy");
    writeFileSync(
      spyHkit,
      `#!/bin/sh\ninput=$(cat)\necho "$*" "::" "$input" >> "${logPath}"\nexit 0\n`,
    );
    chmodSync(spyHkit, 0o755);
    const prevBin = process.env.HKIT_BIN;
    process.env.HKIT_BIN = spyHkit;
    try {
      const factory = await loadPlugin();
      const plugin = await factory({ directory: REPO_ROOT });
      await plugin["tool.execute.before"](
        { tool: "edit", callID: "c1" } as never,
        { args: { filePath: "src/app.ts" } } as never,
      );
      await plugin["tool.execute.after"]({ tool: "edit", callID: "c1" } as never, undefined as never);
    } finally {
      process.env.HKIT_BIN = prevBin;
    }
    const calls = readFileSync(logPath, "utf8").trim().split("\n");
    const preCall = calls.find((line) => line.startsWith("hook pre "));
    const postCall = calls.find((line) => line.startsWith("hook post "));
    expect(preCall).toContain('"tool_use_id":"c1"');
    expect(postCall).toContain('"tool_use_id":"c1"');
    expect(postCall).toContain('"callID":"c1"');
    expect(postCall).toContain("src/app.ts");
  });

  it("forwards tool_response/session_id and appends additionalContext to output.output", async () => {
    const logPath = join(tmp, "post_context_calls.jsonl");
    const spyHkit = join(tmp, "hkit-context");
    writeFileSync(
      spyHkit,
      `#!/bin/sh\ncat >> "${logPath}"\necho '{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"HINT ctx"}}'\nexit 0\n`,
    );
    chmodSync(spyHkit, 0o755);
    const prevBin = process.env.HKIT_BIN;
    process.env.HKIT_BIN = spyHkit;
    try {
      const factory = await loadPlugin();
      const plugin = await factory({ directory: REPO_ROOT });
      const output = { title: "grep", output: "src/app.ts:1:match" };
      const res = (await plugin["tool.execute.after"](
        { tool: "grep", callID: "c1", sessionID: "sess_ctx" } as never,
        output as never,
      )) as { context?: string } | undefined;
      expect(res?.context).toBe("HINT ctx");
      expect(output.output).toBe("src/app.ts:1:match\n\nHINT ctx");
      const posted = JSON.parse(readFileSync(logPath, "utf8").trim());
      expect(posted.session_id).toBe("sess_ctx");
      expect(posted.tool_response).toBe("src/app.ts:1:match");
    } finally {
      process.env.HKIT_BIN = prevBin;
    }
  });

  it("post hook timeout fails open and never stalls the OpenCode tool call", async () => {
    const prevFake = readFileSync(fakeHkit, "utf8");
    writeFileSync(
      fakeHkit,
      '#!/bin/sh\ncase "$1 $2" in "hook post") sleep 10;; esac\nexit 0\n',
    );
    chmodSync(fakeHkit, 0o755);
    try {
      const factory = await loadPlugin();
      const plugin = await factory({ directory: REPO_ROOT });
      const started = Date.now();
      const res = await plugin["tool.execute.after"](
        { tool: "edit", callID: "slow" } as never,
        undefined as never,
      );
      expect(res).toBeUndefined();
      expect(Date.now() - started).toBeLessThan(6_000);
    } finally {
      writeFileSync(fakeHkit, prevFake);
      chmodSync(fakeHkit, 0o755);
    }
  });

  it("posts context_tokens from message.updated into the post hook payload", async () => {
    const logPath = join(tmp, "context_tokens_calls.jsonl");
    const spyHkit = join(tmp, "hkit-ctx-tokens");
    writeFileSync(spyHkit, `#!/bin/sh\ninput=$(cat)\necho "$input" >> "${logPath}"\nexit 0\n`);
    chmodSync(spyHkit, 0o755);
    const prevBin = process.env.HKIT_BIN;
    process.env.HKIT_BIN = spyHkit;
    const lastPost = (): Record<string, unknown> => {
      const calls = readFileSync(logPath, "utf8").trim().split("\n");
      return JSON.parse(calls[calls.length - 1]);
    };
    try {
      const factory = await loadPlugin();
      const plugin = await factory({ directory: REPO_ROOT });
      await plugin["tool.execute.after"](
        { tool: "edit", callID: "c1", sessionID: "s1" } as never,
        undefined as never,
      );
      expect("context_tokens" in lastPost()).toBe(false);
      await plugin.event({
        event: {
          type: "message.updated",
          properties: {
            info: {
              role: "assistant", id: "m1", sessionID: "s1",
              tokens: { input: 1500, output: 10, cache: { read: 20000, write: 0 } },
            },
          },
        },
      } as never);
      await plugin["tool.execute.after"](
        { tool: "edit", callID: "c2", sessionID: "s1" } as never,
        undefined as never,
      );
      expect(lastPost().context_tokens).toBe(21500);
      await plugin.event({
        event: {
          type: "message.updated",
          properties: {
            info: {
              role: "assistant", id: "m2", sessionID: "s1",
              tokens: { input: 1500, cache: { read: 20000, write: 0 } },
            },
          },
        },
      } as never);
      await plugin["tool.execute.after"](
        { tool: "edit", callID: "c3", sessionID: "s1" } as never,
        undefined as never,
      );
      expect(lastPost().context_tokens).toBe(21500);
    } finally {
      process.env.HKIT_BIN = prevBin;
    }
  });
});
