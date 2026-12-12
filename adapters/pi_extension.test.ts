/**
 * Contract tests for the Pi extension adapter (`adapters/pi_extension.ts`).
 * Run: bun test adapters/pi_extension.test.ts
 */
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "bun:test";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const TRACEPARENT = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
const SESSION = "pi_sess_ctx";
const ctx = (sessionId?: string) => ({ sessionManager: { getSessionId: () => sessionId } });

type Handler = (ev?: Record<string, unknown>, ctx?: unknown) => unknown;
type Span = {
  name: string;
  spanId: string;
  parentSpanId: string;
  attributes: { key: string; value: Record<string, string | number> }[];
};
type Exported = { resourceSpans: { scopeSpans: { spans: Span[] }[] }[] };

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
      `printf '%s :: %s\\n' "$*" "$input" >> "$HKIT_LOG"`,
      `case "$2:$input" in`,
      `  pre:*deny_me*) echo "denied by policy" >&2; exit 2;;`,
      `  post:*emit_hint*) echo '{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"PI HINT"}}'; exit 0;;`,
      `  post:*circuit_break*) echo "[hkit HG-CIRCUIT-BREAKER-3X] circuit breaker tripped" >&2; exit 2;;`,
      `  stop:*stop_deny*) echo "[hkit HG-STOP-NO-RECEIPT] run hkit verify" >&2; exit 2;;`,
      `  *) exit 0;;`,
      `esac`,
    ].join("\n") + "\n",
  );
  chmodSync(spyHkit, 0o755);
  prevEnv = {
    HKIT_BIN: process.env.HKIT_BIN,
    HKIT_LOG: process.env.HKIT_LOG,
    HKIT_OTEL_JSONL: process.env.HKIT_OTEL_JSONL,
    TRACEPARENT: process.env.TRACEPARENT,
    ORCA_RUN_ID: process.env.ORCA_RUN_ID,
    OTEL_EXPORTER_OTLP_TRACES_ENDPOINT: process.env.OTEL_EXPORTER_OTLP_TRACES_ENDPOINT,
  };
  process.env.HKIT_BIN = spyHkit;
  process.env.HKIT_LOG = logPath;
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

// Each test owns a fresh extension load and a fresh telemetry/log sink.
beforeEach(() => {
  delete (globalThis as Record<string, unknown>).__hkitPiLoaded;
  rmSync(jsonl, { force: true });
  writeFileSync(logPath, "");
});

async function loadPi(): Promise<Map<string, Handler>> {
  const mod = await import(`./pi_extension.ts?ts=${Date.now()}-${Math.random()}`);
  const handlers = new Map<string, Handler>();
  const prevCwd = process.cwd();
  process.chdir(join(import.meta.dirname, ".."));
  try {
    mod.default({
      on: (event: string, fn: Handler) => { handlers.set(event, fn); },
    });
  } finally {
    process.chdir(prevCwd);
  }
  return handlers;
}

const posted = () =>
  readFileSync(logPath, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l.split(" :: ")[1]!) as Record<string, unknown>);
const exported = (): Exported[] =>
  readFileSync(jsonl, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l) as Exported);
const attr = (s: Span, key: string) => s.attributes.find((a) => a.key === key)?.value;

describe("hkit Pi extension", () => {
  it("preserves string ev.content when appending hint and forwards session_id + toolCallId", async () => {
    const handlers = await loadPi();
    const onCall = handlers.get("tool_call")!;
    const onResult = handlers.get("tool_result")!;

    expect(onCall({ toolName: "read", input: { path: "src/a.ts" }, toolCallId: "call-1" }, ctx(SESSION))).toBeUndefined();
    const strRes = onResult({
      toolName: "read", input: { path: "src/a.ts" }, toolCallId: "call-1",
      content: "emit_hint original string output",
    }, ctx(SESSION)) as { content?: { type: string; text: string }[] };
    expect(strRes.content).toEqual([
      { type: "text", text: "emit_hint original string output" },
      { type: "text", text: "PI HINT" },
    ]);

    const arrRes = onResult({
      toolName: "grep", sessionId: "pi_sess_2", input: { pattern: "emit_hint" },
      toolCall: { id: "call-2" }, content: [{ type: "text", text: "emit_hint array match" }],
    }) as { content?: { type: string; text: string }[] };
    expect(arrRes.content).toEqual([
      { type: "text", text: "emit_hint array match" },
      { type: "text", text: "PI HINT" },
    ]);

    const calls = posted();
    const pre = calls.find((p) => p.tool_name === "read")!;
    expect(pre.session_id).toBe(SESSION);
    expect(pre.toolCallId).toBe("call-1");
    expect(pre.tool_use_id).toBe("call-1");
    const post = calls.find((p) => p.session_id === SESSION && p.tool_response) as Record<string, unknown>;
    expect(post.tool_response).toContain("emit_hint original string output");
    expect(post.toolCallId).toBe("call-1");
    const fallback = calls.find((p) => p.session_id === "pi_sess_2")!;
    expect(fallback.toolCallId).toBe("call-2");
  });

  it("blocks denied pre-tool calls via HKIT_BIN", async () => {
    const handlers = await loadPi();
    const res = handlers.get("tool_call")!({ toolName: "bash", input: { command: "deny_me" } }) as {
      block?: boolean; reason?: string;
    };
    expect(res.block).toBe(true);
    expect(res.reason).toContain("denied by policy");
  });

  it("surfaces a post non-zero exit (circuit breaker) as a block instead of swallowing it", async () => {
    const handlers = await loadPi();
    const res = handlers.get("tool_result")!({
      toolName: "bash", content: "circuit_break: identical failure", isError: true,
    }) as { block?: boolean; reason?: string };
    expect(res.block).toBe(true);
    expect(res.reason).toContain("HG-CIRCUIT-BREAKER-3X");
  });

  it("emits an agent.task root span with llm.call spans from message_end/turn_end usage", async () => {
    const handlers = await loadPi();
    const msg = {
      responseId: "resp-1", role: "assistant", model: "test-model",
      usage: { input: 150, output: 60, reasoning: 30, cacheRead: 100, cacheWrite: 20 },
    };
    handlers.get("message_end")!({ message: msg });
    expect(() => readFileSync(jsonl)).toThrow(); // no export before agent_settled
    handlers.get("turn_end")!({ message: msg });
    handlers.get("agent_settled")!();

    const spans = exported().at(-1)!.resourceSpans[0].scopeSpans[0].spans;
    expect(spans.map((s) => s.name).sort()).toEqual(["agent.task", "llm.call"]);
    const root = spans.find((s) => s.name === "agent.task")!;
    const llm = spans.find((s) => s.name === "llm.call")!;
    expect(llm.parentSpanId).toBe(root.spanId);
    expect(attr(llm, "gen_ai.request.model")?.stringValue).toBe("test-model");
    expect(attr(llm, "gen_ai.usage.input_tokens")?.intValue).toBe("150");
    expect(attr(llm, "gen_ai.usage.output_tokens")?.intValue).toBe("60");
    expect(attr(llm, "gen_ai.usage.reasoning_tokens")?.intValue).toBe("30");
    expect(attr(llm, "gen_ai.usage.cache_read.input_tokens")?.intValue).toBe("100");
    expect(spans.some((s) => s.name === "agent.run" || s.name === "tool.call")).toBe(false);
  });

  it("agent_before_settle appends the stop-gate message and continues without finishing the tracer", async () => {
    const handlers = await loadPi();
    const entries = [{ type: "assistant", message: "done" }];
    const res = handlers.get("agent_before_settle")!({ entries }, ctx("stop_deny")) as {
      entries: Record<string, unknown>[]; continue?: boolean;
    };
    expect(res.continue).toBe(true);
    expect(res.entries).toHaveLength(2);
    expect(res.entries[1]).toEqual({
      type: "custom_message", customType: "hkit-stop-gate",
      content: expect.stringContaining("HG-STOP-NO-RECEIPT"), display: false,
    });
    expect(() => readFileSync(jsonl)).toThrow(); // finish() must not be called here

    const stop = posted().find((p) => p.require_dirty === true)!;
    expect(stop.session_id).toBe("stop_deny");
    expect(stop.require_dirty).toBe(true);

    // Allow path: no injected entry, and the tracer finishes only on agent_settled.
    const allowed = handlers.get("agent_before_settle")!({ entries }, ctx(SESSION));
    expect(allowed).toBeUndefined();
    handlers.get("agent_settled")!();
    expect(exported().at(-1)!.resourceSpans[0].scopeSpans[0].spans.some((s) => s.name === "agent.task")).toBe(true);
  });

  it("session_compact emits a post compaction hook and there is no session_compact_failed reset", async () => {
    const handlers = await loadPi();
    handlers.get("session_compact")!({}, ctx(SESSION));
    const compact = posted().find((p) => p.event === "session.compacted")!;
    expect(compact.compaction).toBe(true);
    expect(compact.session_id).toBe(SESSION);
    expect(handlers.has("session_compact_failed")).toBe(false);
  });

  it("delta-exports a reopened root after a settle followed by new turn activity", async () => {
    const handlers = await loadPi();
    const message = (id: string, input: number) => ({
      responseId: id, role: "assistant", model: "m", usage: { input, output: 10 },
    });
    handlers.get("message_end")!({ message: message("resp-first", 100) });
    handlers.get("agent_settled")!();
    handlers.get("turn_start")!(); // new turn resets agentEnded
    handlers.get("message_end")!({ message: message("resp-next", 200) });
    handlers.get("agent_settled")!();

    const lines = exported();
    expect(lines).toHaveLength(2);
    const first = lines[0].resourceSpans[0].scopeSpans[0].spans;
    const second = lines[1].resourceSpans[0].scopeSpans[0].spans;
    expect(first.map((s) => s.name).sort()).toEqual(["agent.task", "llm.call"]);
    expect(attr(first.find((s) => s.name === "llm.call")!, "gen_ai.usage.input_tokens")?.intValue).toBe("100");
    expect(second.some((s) => s.name === "agent.task")).toBe(true); // reopened root
    expect(second.filter((s) => s.name === "llm.call")).toHaveLength(1);
    expect(attr(second.find((s) => s.name === "llm.call")!, "gen_ai.usage.input_tokens")?.intValue).toBe("200");
    expect(second.some((s) => attr(s, "gen_ai.usage.input_tokens")?.intValue === "100")).toBe(false); // no duplicate
  });

  it("load-once guard suppresses a duplicate repo-local / user-level copy", async () => {
    const first = await loadPi();
    expect(first.has("agent_before_settle")).toBe(true);
    expect((globalThis as Record<string, unknown>).__hkitPiLoaded).toBe("s3");
    const second = await loadPi();
    expect(second.size).toBe(0);
  });

  // SPEC-H45:AC-4
  it("blocks settle when assistant ends with MTPLX suppressed markup notice or broken tool markup, up to bounded cap", async () => {
    const handlers = await loadPi();
    const beforeSettle = handlers.get("agent_before_settle")!;
    const msgEnd = handlers.get("message_end")!;
    const settled = handlers.get("agent_settled")!;

    // 1. MTPLX notice (tb1 pattern) forces continuation even when hook("stop") allows.
    msgEnd({
      message: {
        role: "assistant",
        content: [{
          type: "text",
          text: '[MTPLX: this reply contained tool-call markup ("write") that could not be parsed into an executable call, so it was suppressed and nothing was executed — there was no output and no error.]',
        }],
      },
    });
    const firstBlock = beforeSettle({ entries: [], outcome: "completed" }, ctx(SESSION)) as {
      entries: Record<string, unknown>[]; continue?: boolean;
    };
    expect(firstBlock.continue).toBe(true);
    expect(firstBlock.entries[0]?.customType).toBe("hkit-tooling-guard");

    // 2. Broken [Calling tool: edit(...)] via boundary context (e1 pattern) also forces continuation.
    const secondBlock = beforeSettle({
      entries: [],
      outcome: "completed",
      context: {
        contextMessages: [{
          role: "assistant",
          content: [{ type: "text", text: 'Core behavior works.\n[Calling tool: edit({"path": "etl.py"' }],
        }],
      },
    }, ctx(SESSION)) as { entries: Record<string, unknown>[]; continue?: boolean };
    expect(secondBlock.continue).toBe(true);
    expect(secondBlock.entries[0]?.customType).toBe("hkit-tooling-guard");

    // 3. Consecutive retry cap (MAX_TOOLING_GUARD_CONTINUES = 2) prevents infinite loop.
    expect(beforeSettle({
      entries: [],
      outcome: "completed",
      context: {
        contextMessages: [{ role: "assistant", content: [{ type: "text", text: "<tool_call><function=write>" }] }],
      },
    }, ctx(SESSION))).toBeUndefined();

    // Clean settle resets state; prose quoting the marker or aborted outcome does not block.
    settled();
    expect(beforeSettle({
      entries: [],
      outcome: "aborted",
      context: {
        contextMessages: [{ role: "assistant", content: [{ type: "text", text: '[Calling tool: edit({"path": "x"})]' }] }],
      },
    }, ctx(SESSION))).toBeUndefined();
    expect(beforeSettle({
      entries: [],
      outcome: "completed",
      context: {
        contextMessages: [{ role: "assistant", content: [{ type: "text", text: "MTPLX prints [Calling tool: read_file when it starts a tool. Done." }] }],
      },
    }, ctx(SESSION))).toBeUndefined();
  });

  // SPEC-H47:AC-3 — Pi reports context usage
  it("message_end records context and tool_result post includes context_tokens, context_model, context_window", async () => {
    const handlers = await loadPi();
    const msgEnd = handlers.get("message_end")!;
    const toolResult = handlers.get("tool_result")!;
    const hookCalls = () => posted().filter((p) => p.tool_name === "read");

    // message_end with nvidia provider and model containing provider prefix
    msgEnd({
      message: {
        role: "assistant",
        provider: "nvidia",
        model: "nvidia/nemotron-3-ultra-550b-a55b",
        usage: { input: 100, output: 10, cacheRead: 200, cacheWrite: 50 },
      },
    }, ctx(SESSION));

    const res = toolResult({
      toolName: "read",
      input: { path: "src/a.ts" },
      content: "output",
    }, ctx(SESSION));

    const calls = hookCalls();
    expect(calls).toHaveLength(1);
    expect(calls[0].context_tokens).toBe(350); // 100 + 200 + 50
    expect(calls[0].context_model).toBe("nvidia/nvidia/nemotron-3-ultra-550b-a55b");
    expect(calls[0].context_window).toBeUndefined();
  });

  it("ctx.getContextUsage() and ctx.model supply all three fields", async () => {
    const handlers = await loadPi();
    const toolResult = handlers.get("tool_result")!;
    const hookCalls = () => posted().filter((p) => p.tool_name === "read");

    const ctxWithUsage = {
      sessionManager: { getSessionId: () => SESSION },
      model: { provider: "anthropic", id: "claude-3-5-sonnet", contextWindow: 200000 },
      getContextUsage: () => ({ tokens: 150000, contextWindow: 200000 }),
    };

    const res = toolResult({
      toolName: "read",
      input: { path: "src/a.ts" },
      content: "output",
    }, ctxWithUsage);

    const calls = hookCalls();
    expect(calls).toHaveLength(1);
    expect(calls[0].context_tokens).toBe(150000);
    expect(calls[0].context_model).toBe("anthropic/claude-3-5-sonnet");
    expect(calls[0].context_window).toBe(200000);
  });

  it("session_compact clears cached tokens", async () => {
    const handlers = await loadPi();
    const msgEnd = handlers.get("message_end")!;
    const toolResult = handlers.get("tool_result")!;
    const sessionCompact = handlers.get("session_compact")!;
    const hookCalls = () => posted().filter((p) => p.tool_name === "read");

    msgEnd({
      message: {
        role: "assistant",
        provider: "openai",
        model: "gpt-4o",
        usage: { input: 500, output: 50, cacheRead: 100, cacheWrite: 0 },
      },
    }, ctx(SESSION));

    let res = toolResult({ toolName: "read", input: { path: "a.ts" }, content: "out" }, ctx(SESSION));
    let calls = hookCalls();
    expect(calls[0].context_tokens).toBe(600);
    expect(calls[0].context_model).toBe("openai/gpt-4o");

    sessionCompact({}, ctx(SESSION));

    res = toolResult({ toolName: "read", input: { path: "b.ts" }, content: "out" }, ctx(SESSION));
    calls = hookCalls();
    expect(calls[1].context_tokens).toBeUndefined();
    expect(calls[1].context_model).toBeUndefined();
    expect(calls[1].context_window).toBeUndefined();
  });

  it("message_end with stopReason error does not update context_tokens", async () => {
    const handlers = await loadPi();
    const msgEnd = handlers.get("message_end")!;
    const toolResult = handlers.get("tool_result")!;
    const hookCalls = () => posted().filter((p) => p.tool_name === "read");

    msgEnd({
      message: {
        role: "assistant",
        provider: "anthropic",
        model: "claude-3-5-sonnet",
        usage: { input: 100, output: 10, cacheRead: 200, cacheWrite: 50 },
      },
    }, ctx(SESSION));

    let res = toolResult({ toolName: "read", input: { path: "a.ts" }, content: "out" }, ctx(SESSION));
    let calls = hookCalls();
    expect(calls[0].context_tokens).toBe(350);

    msgEnd({
      message: {
        role: "assistant",
        stopReason: "error",
        provider: "anthropic",
        model: "claude-3-5-sonnet",
        usage: { input: 999999, output: 1, cacheRead: 0, cacheWrite: 0 },
      },
    }, ctx(SESSION));

    res = toolResult({ toolName: "read", input: { path: "b.ts" }, content: "out" }, ctx(SESSION));
    calls = hookCalls();
    expect(calls[1].context_tokens).toBe(350);
    expect(calls[1].context_model).toBe("anthropic/claude-3-5-sonnet");
  });

  it("with no usage, all three fields are omitted", async () => {
    const handlers = await loadPi();
    const toolResult = handlers.get("tool_result")!;
    const hookCalls = () => posted().filter((p) => p.tool_name === "read");

    const res = toolResult({
      toolName: "read",
      input: { path: "src/a.ts" },
      content: "output",
    }, ctx(SESSION));

    const calls = hookCalls();
    expect(calls).toHaveLength(1);
    expect(calls[0].context_tokens).toBeUndefined();
    expect(calls[0].context_model).toBeUndefined();
    expect(calls[0].context_window).toBeUndefined();
  });
});
