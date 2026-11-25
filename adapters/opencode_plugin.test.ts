/**
 * Contract tests for the opencode adapter's OTel instrumentation (WS3a).
 * Runs the plugin against a fake `hkit` binary and a temp HKIT_OTEL_JSONL file;
 * asserts the OTLP/JSON payload shape that `hkit run end` and `harness/eval.py`
 * consume. Run: bun test adapters/opencode_plugin.test.ts
 */
import { describe, it, expect, beforeAll, afterAll } from "bun:test";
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
  // Fake hkit: exit 2 (deny) when the payload mentions "deny_me", else allow.
  writeFileSync(
    fakeHkit,
    '#!/bin/sh\ninput=$(cat)\ncase "$input" in *deny_me*) echo "denied by policy" >&2; exit 2;; *) exit 0;; esac\n',
  );
  chmodSync(fakeHkit, 0o755);
  process.env.HKIT_BIN = fakeHkit;
  process.env.HKIT_OTEL_JSONL = jsonl;
  process.env.TRACEPARENT = TRACEPARENT;
  process.env.TRACESTATE = "orcarun=test-run,orcawt=test-wt,orcaagent=opencode";
  process.env.ORCA_AGENT = "opencode";
  process.env.ORCA_RUN_ID = "test-run";
  // Never hit the network in tests.
  process.env.OTEL_EXPORTER_OTLP_TRACES_ENDPOINT = "http://127.0.0.1:9/unreachable";
});

afterAll(() => {
  rmSync(tmp, { recursive: true, force: true });
});

type PluginFactory = (ctx: { directory: string }) => Promise<
  Record<string, (input: never, output?: never) => unknown>
>;

async function loadPlugin(): Promise<PluginFactory> {
  // Fresh module per test so HKIT_* env is honored. OpenCode requires the
  // default export to be a definition object with `id` + `server` factory.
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

  it("tool lifecycle emits OTLP spans correlated to the hkit TRACEPARENT", async () => {
    const factory = await loadPlugin();
    const plugin = await factory({ directory: REPO_ROOT });
    await plugin["tool.execute.before"]({ tool: "bash" } as never, { args: { command: "ls" } } as never);
    await plugin["tool.execute.after"]({ tool: "bash", error: undefined } as never, undefined as never);
    await plugin["session.idle"]({} as never, undefined as never);

    const lines = readFileSync(jsonl, "utf8").trim().split("\n");
    expect(lines.length).toBe(1);
    const payload = JSON.parse(lines[0]);
    const spans = payload.resourceSpans[0].scopeSpans[0].spans;
    const names = spans.map((s: { name: string }) => s.name).sort();
    expect(names).toEqual(["agent.task", "tool.call"]);

    const root = spans.find((s: { name: string }) => s.name === "agent.task");
    const tool = spans.find((s: { name: string }) => s.name === "tool.call");
    // Correlated to the incoming hkit TRACEPARENT (trace-id + parent span-id).
    expect(root.traceId).toBe("4bf92f3577b34da6a3ce929d0e0e4736");
    expect(root.parentSpanId).toBe("00f067aa0ba902b7");
    expect(tool.traceId).toBe(root.traceId);
    expect(tool.parentSpanId).toBe(root.spanId);
    // Attributes the eval pipeline relies on.
    const attr = (s: { attributes: { key: string; value: Record<string, string> }[] }, key: string) =>
      s.attributes.find((a) => a.key === key)?.value.stringValue;
    expect(attr(tool, "code.function")).toBe("bash");
    expect(attr(tool, "hkit.phase")).toBe("post");
    expect(attr(tool, "hkit.error")).toBeUndefined(); // no hkit.error attr on success (metrics counts presence)
    const hookPre = tool.events.find((e: { name: string }) => e.name === "hook.pre");
    expect(hookPre?.attributes.find((a: { key: string }) => a.key === "hkit.decision")?.value.stringValue).toBe("allow");
    const hookPost = tool.events.find((e: { name: string }) => e.name === "hook.post");
    expect(hookPost?.attributes.find((a: { key: string }) => a.key === "hkit.circuit_breaker")?.value.stringValue).toBe("reset");
  });

  it("deny decision from the hkit hook is propagated and recorded", async () => {
    const factory = await loadPlugin();
    const plugin = await factory({ directory: REPO_ROOT });
    const res = (await plugin["tool.execute.before"](
      { tool: "bash" } as never,
      { args: { command: "deny_me" } } as never,
    )) as { block?: boolean; reason?: string } | undefined;
    expect(res?.block).toBe(true);
    expect(res?.reason ?? "").toMatch(/denied by policy/);
    await plugin["session.idle"]({} as never, undefined as never);
    const lines = readFileSync(jsonl, "utf8").trim().split("\n");
    const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans;
    const tool = spans.find((s: { name: string }) => s.name === "tool.call");
    const hookPre = tool.events.find((e: { name: string }) => e.name === "hook.pre");
    expect(hookPre?.attributes.find((a: { key: string }) => a.key === "hkit.decision")?.value.stringValue).toBe("deny");
  });

  it("missing TRACEPARENT + ORCA_AGENT_SESSION_ID seeds env via hkit run wrap", async () => {
    // Fake hkit mimicking `run wrap`: writes meta.json and prints the run line.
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
      // The tracer must parent to the seeded TRACEPARENT.
      await plugin["tool.execute.before"]({ tool: "bash" } as never, { args: {} } as never);
      await plugin["session.idle"]({} as never, undefined as never);
      const lines = readFileSync(jsonl, "utf8").trim().split("\n");
      const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans;
      const root = spans.find((s: { name: string }) => s.name === "agent.task");
      expect(root.traceId).toBe("4bf92f3577b34da6a3ce929d0e0e4736");
      expect(root.parentSpanId).toBe("00f067aa0ba902b7");
    } finally {
      // Restore shared-test env (TRACEPARENT restored by the malformed test too).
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
    // First update creates the span; second refreshes the token counters.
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
    // User messages and malformed payloads must not emit spans.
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
    // No prompt/completion content in any attribute.
    const raw = JSON.stringify(payload);
    expect(raw.includes("msg_u") || raw.includes("msg_x")).toBeFalsy();
  });

  it("agent.task span normalizes identity (orca.agent + gen_ai.system) and tool errors set hkit.error", async () => {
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
      const tool = spans.find((s: { name: string }) => s.name === "tool.call");
      expect(attr(tool, "hkit.error")).toBe("boom"); // metrics.rs reads hkit.error for tool_calls_failed
      expect(attr(tool, "tool.error")).toBe("boom");
      expect((tool as { status?: { code?: number } }).status?.code).toBe(2);
    } finally {
      process.env.ORCA_AGENT = "opencode";
    }
  });

  it("OpenCode v2 setup(ctx) hooks tools, records step tokens, enforces deny, and flushes on idle", async () => {
    const prevFake = readFileSync(fakeHkit, "utf8");
    writeFileSync(
      fakeHkit,
      '#!/bin/sh\ninput=$(cat)\ncase "$input" in *deny_me*) echo "denied by policy" >&2; exit 2;; *) exit 0;; esac\n',
    );
    chmodSync(fakeHkit, 0o755);
    try {
      const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
      expect(typeof mod.default.setup).toBe("function");

      const toolHooks = new Map<string, (ev: Record<string, unknown>) => Promise<void> | void>();
      let disposedHooks = 0;
      let finishStream: (() => void) | null = null;
      const readyToFinish = new Promise<void>((resolve) => {
        finishStream = resolve;
      });
      let streamDoneResolve: (() => void) | null = null;
      const streamDone = new Promise<void>((resolve) => {
        streamDoneResolve = resolve;
      });
      const dispose = await mod.default.setup({
        directory: REPO_ROOT,
        tool: {
          hook: (name: string, fn: (ev: Record<string, unknown>) => Promise<void> | void) => {
            toolHooks.set(name, fn);
            return {
              dispose: () => {
                disposedHooks += 1;
              },
            };
          },
        },
        event: {
          subscribe: async function* () {
            yield {
              type: "session.step.started",
              data: { assistantMessageID: "msg_v2", model: { modelID: "hy4-flash-free" } },
            };
            await readyToFinish;
            yield { type: "session.step.ended", data: { assistantMessageID: "msg_v2", tokens: { input: 220, output: 45 } } };
            yield { type: "session.execution.succeeded", data: { sessionID: "sess_v2" } };
            streamDoneResolve?.();
          },
        },
      });

      const before = toolHooks.get("execute.before");
      const after = toolHooks.get("execute.after");
      expect(typeof before).toBe("function");
      expect(typeof after).toBe("function");

      await before?.({ id: "call_1", tool: "shell", input: { command: "ls" } });
      await after?.({ id: "call_1", tool: "shell", status: "completed" });
      await expect(before?.({ id: "call_deny", tool: "shell", input: { command: "deny_me" } })).rejects.toThrow(
        /denied by policy/,
      );
      await after?.({ id: "call_deny", tool: "shell", status: "error", error: "denied" });

      finishStream?.();
      await streamDone;
      await dispose();
      expect(disposedHooks).toBe(2);

      const lines = readFileSync(jsonl, "utf8").trim().split("\n");
      const payload = JSON.parse(lines[lines.length - 1]);
      const spans = payload.resourceSpans[0].scopeSpans[0].spans;
      const names = spans.map((s: { name: string }) => s.name);
      expect(names).toContain("agent.task");
      expect(names.filter((n: string) => n === "tool.call").length).toBe(2);
      const llm = spans.filter((s: { name: string }) => s.name === "llm.call");
      expect(llm.length).toBe(1);
      const attr = (s: { attributes: { key: string; value: Record<string, string> }[] }, key: string) =>
        s.attributes.find((a) => a.key === key)?.value;
      expect(attr(llm[0], "gen_ai.request.model").stringValue).toBe("hy4-flash-free");
      expect(attr(llm[0], "gen_ai.usage.input_tokens").intValue).toBe("220");
      expect(attr(llm[0], "gen_ai.usage.output_tokens").intValue).toBe("45");
    } finally {
      writeFileSync(fakeHkit, prevFake);
      chmodSync(fakeHkit, 0o755);
    }
  });

  it("OpenCode v2 step.ended without numeric tokens stamps end time but preserves token counts", async () => {
    const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
    let streamDoneResolve: (() => void) | null = null;
    const streamDone = new Promise<void>((resolve) => {
      streamDoneResolve = resolve;
    });
    const dispose = await mod.default.setup({
      directory: REPO_ROOT,
      event: {
        subscribe: async function* () {
          yield {
            type: "session.step.started",
            data: { assistantMessageID: "msg_no_tokens", model: { modelID: "hy4-flash-free" } },
          };
          // Tokens arrive via message.updated (the canonical path).
          yield {
            type: "message.updated",
            data: {
              info: {
                role: "assistant",
                id: "msg_no_tokens",
                modelID: "hy4-flash-free",
                tokens: { input: 10, output: 20 },
              },
            },
          };
          // Step ends with a non-numeric/absent token payload. The end time must
          // still be refreshed, without clobbering the 10/20 counts above.
          yield { type: "session.step.ended", data: { assistantMessageID: "msg_no_tokens" } };
          yield { type: "session.execution.succeeded", data: { sessionID: "sess_no_tokens" } };
          streamDoneResolve?.();
        },
      },
    });
    await streamDone;
    await dispose();

    const lines = readFileSync(jsonl, "utf8").trim().split("\n");
    const payload = JSON.parse(lines[lines.length - 1]);
    const spans = payload.resourceSpans[0].scopeSpans[0].spans;
    const llm = spans.filter((s: { name: string }) => s.name === "llm.call");
    expect(llm.length).toBe(1);
    const attr = (s: { attributes: { key: string; value: Record<string, string> }[] }, key: string) =>
      s.attributes.find((a) => a.key === key)?.value;
    // Token counts from message.updated were not overwritten to 0/0.
    expect(attr(llm[0], "gen_ai.usage.input_tokens").intValue).toBe("10");
    expect(attr(llm[0], "gen_ai.usage.output_tokens").intValue).toBe("20");
    // End time was stamped (non-empty and not earlier than start).
    expect(BigInt(llm[0].endTimeUnixNano) >= BigInt(llm[0].startTimeUnixNano)).toBe(true);
  });

  it("OpenCode v2 setup(ctx) ignores TUI contexts safely", async () => {
    const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
    const dispose = await mod.default.setup({
      directory: REPO_ROOT,
      ui: { router: { current: () => "/" } },
      data: { listen: () => {} },
    });
    expect(typeof dispose).toBe("function");
    await dispose();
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
    const postCall = calls.find((line) => line.startsWith("hook post "));
    expect(postCall).toBeDefined();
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

  it("OpenCode v2 execute.after forwards raw.result.content and raw.output and appends additionalContext", async () => {
    const spyHkit = join(tmp, "hkit-v2-context");
    const logPath = join(tmp, "v2_context_calls.jsonl");
    writeFileSync(
      spyHkit,
      `#!/bin/sh\nprintf '%s\\n' "$(cat)" >> "${logPath}"\necho '{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"V2 HINT"}}'\nexit 0\n`,
    );
    chmodSync(spyHkit, 0o755);
    const prevBin = process.env.HKIT_BIN;
    process.env.HKIT_BIN = spyHkit;
    try {
      const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
      const toolHooks = new Map<string, (ev: Record<string, unknown>) => Promise<void> | void>();
      const dispose = await mod.default.setup({
        directory: REPO_ROOT,
        tool: {
          hook: (name: string, fn: (ev: Record<string, unknown>) => Promise<void> | void) => {
            toolHooks.set(name, fn);
            return {};
          },
        },
      });
      const after = toolHooks.get("execute.after");
      const raw = { id: "v2ctx", tool: "grep", status: "completed", output: "src/a.ts:9:hit" };
      await after?.(raw);
      expect(raw.output).toBe("src/a.ts:9:hit\n\nV2 HINT");
      const rawV2 = {
        id: "v2real",
        tool: "grep",
        sessionID: "ses_real",
        status: "completed",
        result: {
          content: [{ type: "text", text: "Found 1 matches\n/repo/src/a.py:\n  Line 12: def f():" }],
        },
      };
      await after?.(rawV2);
      expect(rawV2.result.content).toEqual([
        { type: "text", text: "Found 1 matches\n/repo/src/a.py:\n  Line 12: def f():" },
        { type: "text", text: "V2 HINT" },
      ]);
      const lines = readFileSync(logPath, "utf8").trim().split("\n");
      const second = JSON.parse(lines[1]);
      expect(second.tool_response).toContain("/repo/src/a.py:");
      expect(second.session_id).toBe("ses_real");
      await dispose();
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
      // Bounded at 3s; never inherit the fake hook's 10s sleep.
      expect(Date.now() - started).toBeLessThan(6_000);
    } finally {
      writeFileSync(fakeHkit, prevFake);
      chmodSync(fakeHkit, 0o755);
    }
  });

  it("emits reasoning/cache tokens, hkit.read_mode, and claimed vs delivered hint attrs", async () => {
    const spyHkit = join(tmp, "hkit-telemetry-attrs");
    writeFileSync(
      spyHkit,
      '#!/bin/sh\ninput=$(cat)\ncase "$input" in *emit_hint*) echo \'{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"TELEM HINT"}}\';; esac\nexit 0\n',
    );
    chmodSync(spyHkit, 0o755);
    const prevBin = process.env.HKIT_BIN;
    process.env.HKIT_BIN = spyHkit;
    try {
      const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
      const toolHooks = new Map<string, (ev: Record<string, unknown>) => Promise<void> | void>();
      let emitDone: (() => void) | null = null;
      const donePromise = new Promise<void>((resolve) => {
        emitDone = resolve;
      });
      const msgInfo = {
        id: "msg_telem",
        role: "assistant",
        modelID: "hy4-flash-free",
        tokens: { input: 100, output: 20, reasoning: 35, cache: { read: 800, write: 50 } },
      };
      const stepData = {
        assistantMessageID: "msg_step_telem",
        model: "hy4-flash-free",
        tokens: { input: 120, output: 30, reasoning: 40, cache: { read: 900, write: 10 } },
      };
      const dispose = await mod.default.setup({
        directory: REPO_ROOT,
        tool: {
          hook: (name: string, fn: (ev: Record<string, unknown>) => Promise<void> | void) => {
            toolHooks.set(name, fn);
            return {};
          },
        },
        event: {
          subscribe: async function* () {
            yield { type: "message.updated", data: { info: msgInfo } };
            yield { type: "session.step.ended", data: stepData };
            emitDone?.();
          },
        },
      });
      await donePromise;
      const before = toolHooks.get("execute.before")!;
      const after = toolHooks.get("execute.after")!;

      // directory read -> no read_mode; read offset=0 -> full; read limit=20 -> range; edit with writable result -> claimed+delivered=true; edit without writable result -> claimed=true, delivered=false
      await before({ id: "r0", tool: "read", input: { filePath: REPO_ROOT } });
      await after({ id: "r0", tool: "read", status: "completed", output: "dir" });

      await before({ id: "r1", tool: "read", input: { filePath: "a.ts", offset: 0 } });
      await after({ id: "r1", tool: "read", status: "completed", output: "ok" });

      await before({ id: "r2", tool: "read", input: { filePath: "a.ts", limit: 20 } });
      await after({ id: "r2", tool: "read", status: "completed", output: "ok" });

      await before({ id: "e1", tool: "edit", input: { filePath: "emit_hint.ts" } });
      const deliveredRaw = { id: "e1", tool: "edit", status: "completed", result: { content: [{ type: "text", text: "done" }] } };
      await after(deliveredRaw);
      expect(deliveredRaw.result.content.length).toBe(2);

      await before({ id: "e2", tool: "edit", input: { filePath: "emit_hint.ts" } });
      await after({ id: "e2", tool: "edit", status: "completed" });

      await dispose();

      const lines = readFileSync(jsonl, "utf8").trim().split("\n");
      const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans as {
        name: string;
        attributes: { key: string; value: { stringValue?: string; intValue?: string } }[];
      }[];
      const strAttr = (s: (typeof spans)[number], k: string) => s.attributes.find((a) => a.key === k)?.value.stringValue;
      const intAttr = (s: (typeof spans)[number], k: string) => s.attributes.find((a) => a.key === k)?.value.intValue;

      const llms = spans.filter((s) => s.name === "llm.call");
      expect(llms.length).toBe(2);
      expect(intAttr(llms[0], "gen_ai.usage.reasoning_tokens")).toBe("35");
      expect(intAttr(llms[0], "gen_ai.usage.cache_read.input_tokens")).toBe("800");
      expect(intAttr(llms[0], "gen_ai.usage.cache_creation.input_tokens")).toBe("50");
      expect(intAttr(llms[1], "gen_ai.usage.reasoning_tokens")).toBe("40");
      expect(intAttr(llms[1], "gen_ai.usage.cache_read.input_tokens")).toBe("900");

      const tools = spans.filter((s) => s.name === "tool.call");
      expect(tools.length).toBe(5);
      expect(strAttr(tools[0], "hkit.read_mode")).toBeUndefined();
      expect(strAttr(tools[1], "hkit.read_mode")).toBe("full");
      expect(strAttr(tools[1], "hkit.hint_claimed")).toBe("false");
      expect(strAttr(tools[1], "hkit.hint_delivered")).toBe("false");
      expect(strAttr(tools[2], "hkit.read_mode")).toBe("range");
      expect(strAttr(tools[3], "hkit.hint_claimed")).toBe("true");
      expect(strAttr(tools[3], "hkit.hint_delivered")).toBe("true");
      expect(strAttr(tools[4], "hkit.hint_claimed")).toBe("true");
      expect(strAttr(tools[4], "hkit.hint_delivered")).toBe("false");
    } finally {
      process.env.HKIT_BIN = prevBin;
    }
  });

  it("v2 runtime forwards session_id on pre/compaction and blocks when pre exits non-zero", async () => {
    const dir = mkdtempSync(join(tmpdir(), "hkit-oc-v2-loop-"));
    writeFileSync(join(dir, "harness.yaml"), "version: 1\n");
    const logFile = join(dir, "calls.jsonl");
    const stubBin = join(dir, "hkit");
    writeFileSync(stubBin, [
      "#!/usr/bin/env bun",
      `import { appendFileSync, readFileSync } from "node:fs";`,
      "const args = process.argv.slice(2), input = readFileSync(0, 'utf8');",
      `appendFileSync(${JSON.stringify(logFile)}, JSON.stringify({ args, body: JSON.parse(input || "{}") }) + "\\n");`,
      "if (args[0] === 'hook' && args[1] === 'pre' && input.includes('block_me')) { console.error('[hkit HG-LOOP-READ-3X] blocked'); process.exit(2); }",
    ].join("\n"), { mode: 0o755 });
    const prevBin = process.env.HKIT_BIN;
    process.env.HKIT_BIN = stubBin;
    try {
      const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
      const toolHooks = new Map<string, (ev: Record<string, unknown>) => Promise<void> | void>();
      const dispose = await mod.default.setup({
        directory: dir,
        tool: { hook: (name: string, fn: (ev: Record<string, unknown>) => Promise<void> | void) => { toolHooks.set(name, fn); return {}; } },
        event: { subscribe: async function* () { yield { type: "session.compacted", data: { sessionID: "ses_loop" } }; } },
      });
      await new Promise((r) => setTimeout(r, 20));
      const before = toolHooks.get("execute.before")!;
      await before({ id: "c1", tool: "read", sessionID: "ses_loop", input: { filePath: "a.ts" } });
      await expect(before({ id: "c2", tool: "read", sessionID: "ses_loop", input: { filePath: "block_me.ts" } })).rejects.toThrow("HG-LOOP-READ-3X");
      await dispose();
      const logged = readFileSync(logFile, "utf8").trim().split("\n").map((l) => JSON.parse(l) as { args: string[]; body: Record<string, unknown> });
      expect(logged.some((c) => c.args[1] === "post" && c.body.compaction === true && c.body.session_id === "ses_loop")).toBe(true);
      expect(logged.some((c) => c.args[1] === "pre" && c.body.session_id === "ses_loop")).toBe(true);
    } finally { process.env.HKIT_BIN = prevBin; }
  });

  it("records hkit.loop_warned without inflating hint_claimed when post emits only loop-guard warning", async () => {
    const dir = mkdtempSync(join(tmpdir(), "hkit-oc-loop-attr-"));
    writeFileSync(join(dir, "harness.yaml"), "version: 1\n");
    const jsonl = join(dir, ".storage", "harness", "runs", "wrap_loop", "trace.otlp.json");
    const stubBin = join(dir, "hkit");
    writeFileSync(stubBin, [
      "#!/bin/sh", "cat >/dev/null",
      'if [ "$1" = "hook" ] && [ "$2" = "post" ]; then echo \'{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"[hkit loop-guard] Already ran identical read"}}\'; fi',
    ].join("\n"), { mode: 0o755 });
    const prevBin = process.env.HKIT_BIN, prevJsonl = process.env.HKIT_OTEL_JSONL;
    process.env.HKIT_BIN = stubBin; process.env.HKIT_OTEL_JSONL = jsonl;
    try {
      const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
      const hooks = await mod.HkitOpenCodePlugin({ directory: dir });
      await hooks["tool.execute.before"]({ tool: "read", callID: "l1" }, { args: { filePath: "a.ts" } });
      const out = { output: "content" };
      await hooks["tool.execute.after"]({ tool: "read", callID: "l1" }, out);
      expect(out.output).toContain("[hkit loop-guard]");
      await hooks["session.idle"]();
      const span = JSON.parse(readFileSync(jsonl, "utf8").trim().split("\n").pop()!).resourceSpans[0].scopeSpans[0].spans.find((s: { name: string }) => s.name === "tool.call");
      const attr = (k: string) => span.attributes.find((a: { key: string; value: { stringValue?: string } }) => a.key === k)?.value.stringValue;
      expect(attr("hkit.hint_claimed")).toBe("false"); expect(attr("hkit.hint_delivered")).toBe("false"); expect(attr("hkit.loop_warned")).toBe("true");
    } finally { process.env.HKIT_BIN = prevBin; if (prevJsonl === undefined) delete process.env.HKIT_OTEL_JSONL; else process.env.HKIT_OTEL_JSONL = prevJsonl; }
  });

  it("ignores child subagent session.idle and detects compaction from summary or token drop", async () => {
    const dir = mkdtempSync(join(tmpdir(), "hkit-oc-subagent-compact-"));
    writeFileSync(join(dir, "harness.yaml"), "version: 1\n");
    const jsonl = join(dir, ".storage", "harness", "runs", "wrap_sub", "trace.otlp.json");
    const postLog = join(dir, "posts.jsonl");
    const stubBin = join(dir, "hkit");
    writeFileSync(stubBin, [
      "#!/usr/bin/env bun",
      `import { appendFileSync, readFileSync } from "node:fs";`,
      `if (process.argv[3] === 'post') appendFileSync(${JSON.stringify(postLog)}, readFileSync(0, 'utf8') + "\\n");`,
    ].join("\n"), { mode: 0o755 });
    const prevBin = process.env.HKIT_BIN, prevJsonl = process.env.HKIT_OTEL_JSONL;
    process.env.HKIT_BIN = stubBin; process.env.HKIT_OTEL_JSONL = jsonl;
    try {
      const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
      let emitDone: (() => void) | null = null;
      const done = new Promise<void>((r) => { emitDone = r; });
      const dispose = await mod.default.setup({
        directory: dir,
        tool: { hook: () => ({}) },
        event: { subscribe: async function* () {
          yield { type: "message.updated", data: { info: { id: "m1", role: "assistant", sessionID: "ses_root", modelID: "m", tokens: { input: 20000, output: 100 } } } };
          yield { type: "session.idle", data: { sessionID: "ses_child" } };
          yield { type: "message.updated", data: { info: { id: "m2", role: "assistant", sessionID: "ses_root", modelID: "m", tokens: { input: 4000, output: 50 } } } };
          yield { type: "session.idle", data: { sessionID: "ses_root" } };
          emitDone?.();
        } },
      });
      await done;
      await new Promise((r) => setTimeout(r, 20));
      await dispose();
      const llms = readFileSync(jsonl, "utf8").trim().split("\n").flatMap((l) => JSON.parse(l).resourceSpans[0].scopeSpans[0].spans).filter((s: { name: string }) => s.name === "llm.call");
      expect(llms.length).toBe(2);
      const posts = readFileSync(postLog, "utf8").trim().split("\n").map((l) => JSON.parse(l) as Record<string, unknown>);
      expect(posts.some((p) => p.compaction === true && p.session_id === "ses_root")).toBe(true);
    } finally {
      process.env.HKIT_BIN = prevBin;
      if (prevJsonl === undefined) delete process.env.HKIT_OTEL_JSONL; else process.env.HKIT_OTEL_JSONL = prevJsonl;
    }
  });

  it("handles OpenCode v2.3.2 session.compaction.started/ended dedupe, total context fallback, and shell read_mode", async () => {
    const dir = mkdtempSync(join(tmpdir(), "hkit-oc-v232-"));
    writeFileSync(join(dir, "harness.yaml"), "version: 1\n");
    const jsonl = join(dir, ".storage", "harness", "runs", "wrap_v232", "trace.otlp.json");
    const postLog = join(dir, "posts.jsonl");
    const stubBin = join(dir, "hkit");
    writeFileSync(stubBin, [
      "#!/usr/bin/env bun",
      `import { appendFileSync, readFileSync } from "node:fs";`,
      `if (process.argv[3] === 'post') appendFileSync(${JSON.stringify(postLog)}, readFileSync(0, 'utf8') + "\\n");`,
    ].join("\n"), { mode: 0o755 });
    const prevBin = process.env.HKIT_BIN, prevJsonl = process.env.HKIT_OTEL_JSONL;
    process.env.HKIT_BIN = stubBin; process.env.HKIT_OTEL_JSONL = jsonl;
    try {
      const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
      const toolHooks = new Map<string, (ev: Record<string, unknown>) => Promise<void> | void>();
      let emitDone: (() => void) | null = null;
      const done = new Promise<void>((r) => { emitDone = r; });
      const dispose = await mod.default.setup({
        directory: dir,
        tool: { hook: (name: string, fn: (ev: Record<string, unknown>) => Promise<void> | void) => { toolHooks.set(name, fn); return {}; } },
        event: { subscribe: async function* () {
          yield { type: "message.updated", data: { info: { id: "m1", role: "assistant", sessionID: "s", modelID: "m", tokens: { input: 30000, output: 100, cache: { read: 18000 } } } } };
          yield { type: "session.compaction.started", data: { sessionID: "s" } };
          yield { type: "message.updated", data: { info: { id: "m_sum", role: "assistant", sessionID: "s", modelID: "m", summary: true, tokens: { input: 2000, output: 300 } } } };
          yield { type: "session.compaction.ended", data: { sessionID: "s" } };
          yield { type: "message.updated", data: { info: { id: "m2", role: "assistant", sessionID: "s", modelID: "m", tokens: { input: 1000, output: 100, cache: { read: 15000 } } } } };
          yield { type: "message.updated", data: { info: { id: "m3", role: "assistant", sessionID: "s", modelID: "m", tokens: { input: 42000, output: 100, cache: { read: 500 } } } } };
          yield { type: "message.updated", data: { info: { id: "m4", role: "assistant", sessionID: "s", modelID: "m", tokens: { input: 1000, output: 100, cache: { read: 41000 } } } } };
          yield { type: "message.updated", data: { info: { id: "m5", role: "assistant", sessionID: "s", modelID: "m", tokens: { input: 1500, output: 100, cache: { read: 14500 } } } } };
          emitDone?.();
        } },
      });
      await done; await new Promise((r) => setTimeout(r, 20));
      const before = toolHooks.get("execute.before")!;
      await before({ id: "s1", tool: "shell", sessionID: "s", input: { command: "cat web/a.ts 2>&1" } });
      await before({ id: "s2", tool: "shell", sessionID: "s", input: { command: "sed -n '1,30p' web/a.ts 2>&1" } });
      await dispose();
      const posts = readFileSync(postLog, "utf8").trim().split("\n").map((l) => JSON.parse(l) as Record<string, unknown>);
      expect(posts.filter((p) => p.compaction === true).length).toBe(2);
      const toolSpans = readFileSync(jsonl, "utf8").trim().split("\n").flatMap((l) => JSON.parse(l).resourceSpans[0].scopeSpans[0].spans).filter((s: { name: string }) => s.name === "tool.call");
      expect(toolSpans.map((sp: { attributes: { key: string; value: { stringValue?: string } }[] }) => sp.attributes.find((a) => a.key === "hkit.read_mode")?.value.stringValue)).toEqual(["shell_full", "shell_range"]);
    } finally { process.env.HKIT_BIN = prevBin; if (prevJsonl === undefined) delete process.env.HKIT_OTEL_JSONL; else process.env.HKIT_OTEL_JSONL = prevJsonl; }
  });
});
