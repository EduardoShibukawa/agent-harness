/**
 * Stop-gate hardening tests for the OpenCode adapter's `experimental.idle` hook.
 * Covers synthetic enqueue on deny, root/background guards, the passive fallback
 * path, and the `hkit.stop_unsatisfied` telemetry marker.
 * Run: bun test adapters/opencode_plugin_stop.test.ts
 */
import { describe, it, expect, beforeAll, afterAll, beforeEach } from "bun:test";
import { mkdtempSync, readFileSync, writeFileSync, chmodSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const REPO_ROOT = join(import.meta.dirname, "..");
const TRACEPARENT = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
const ROOT_SID = "sess_root";

let tmp: string;
let jsonl: string;
let fakeHkit: string;
let logPath: string;
let savedAutoVerify: string | undefined;

const FAKE_SCRIPT = `#!/bin/sh
input=$(cat)
echo "$2 auto=$HKIT_AUTO_VERIFY :: $input" >> "$HKIT_STOP_LOG"
if [ "$1" = "hook" ] && [ "$2" = "stop" ]; then
  case "$FAKE_STOP_MODE" in
    deny) echo '[hkit HG-STOP-NO-RECEIPT] no receipt after stop | Hint: run \`hkit verify --diff\`' >&2; exit 2;;
    unsatisfied) echo '{"rule_id":"HG-STOP-UNSATISFIED","hookSpecificOutput":{"hookEventName":"Stop","additionalContext":"HG-STOP-UNSATISFIED: retry cap exhausted"}}'; exit 0;;
  esac
fi
exit 0
`;

type Handler = (evt: Record<string, unknown>) => Promise<void> | void;
const clearLog = () => writeFileSync(logPath, "");
const stopCalls = () =>
  readFileSync(logPath, "utf8").trim().split("\n").filter((l) => l.startsWith("stop auto="));

async function setup(opts: { withIdleHook?: boolean } = {}) {
  const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
  const idleHooks: Handler[] = [];
  const toolHooks = new Map<string, Handler>();
  const synthetics: Record<string, unknown>[] = [];
  const ctx: Record<string, unknown> = {
    directory: REPO_ROOT,
    tool: { hook: (name: string, fn: Handler) => { toolHooks.set(name, fn); return {}; } },
    event: { subscribe: async function* () {} },
  };
  if (opts.withIdleHook !== false) {
    ctx.session = {
      hook: (name: string, fn: Handler) => {
        if (name === "experimental.idle") idleHooks.push(fn);
        return {};
      },
      synthetic: async (input: Record<string, unknown>) => { synthetics.push(input); return {}; },
    };
  }
  const dispose = await mod.default.setup(ctx);
  // Establish the root session id through a tool call carrying ROOT_SID.
  await toolHooks.get("execute.before")!({ id: "seed", tool: "bash", sessionID: ROOT_SID, input: {} });
  return { idleHooks, toolHooks, synthetics, dispose, mod };
}

beforeAll(() => {
  savedAutoVerify = process.env.HKIT_AUTO_VERIFY;
  delete process.env.HKIT_AUTO_VERIFY;
  tmp = mkdtempSync(join(tmpdir(), "opencode-stop-test-"));
  jsonl = join(tmp, "trace.jsonl");
  fakeHkit = join(tmp, "hkit");
  logPath = join(tmp, "hookcalls.log");
  writeFileSync(fakeHkit, FAKE_SCRIPT);
  chmodSync(fakeHkit, 0o755);
  writeFileSync(logPath, "");
  process.env.HKIT_BIN = fakeHkit;
  process.env.HKIT_OTEL_JSONL = jsonl;
  process.env.HKIT_STOP_LOG = logPath;
  process.env.FAKE_STOP_MODE = "";
  process.env.TRACEPARENT = TRACEPARENT;
  process.env.TRACESTATE = "orcaagent=opencode";
  process.env.ORCA_AGENT = "opencode";
  process.env.ORCA_RUN_ID = "stop-test";
  process.env.OTEL_EXPORTER_OTLP_TRACES_ENDPOINT = "http://127.0.0.1:9/unreachable";
});

afterAll(() => {
  if (savedAutoVerify === undefined) delete process.env.HKIT_AUTO_VERIFY;
  else process.env.HKIT_AUTO_VERIFY = savedAutoVerify;
  rmSync(tmp, { recursive: true, force: true });
});
// Each test owns a fresh plugin load; clear the process-wide load-once marker.
beforeEach(() => { delete (globalThis as Record<string, unknown>).__hkitOpenCodeLoaded; });

describe("OpenCode stop-gate hardening", () => {
  it("deny enqueues a synthetic message tagged with the rule id", async () => {
    process.env.FAKE_STOP_MODE = "deny";
    clearLog();
    const s = await setup();
    expect(s.idleHooks.length).toBe(1);
    await s.idleHooks[0]({ sessionID: ROOT_SID });
    expect(s.synthetics.length).toBe(1);
    const synthetic = s.synthetics[0];
    expect(synthetic.sessionID).toBe(ROOT_SID);
    expect(synthetic.metadata).toEqual({ source: "hkit", rule_id: "HG-STOP-NO-RECEIPT" });
    expect(String(synthetic.text)).toContain(" HG-STOP-NO-RECEIPT");
    const calls = stopCalls();
    expect(calls.length).toBe(1);
    expect(calls[0]).toContain('"require_dirty":true');
    await s.dispose();
    // Active idle hook owns the gate: shutdown must not issue a second stop call.
    expect(stopCalls().length).toBe(1);
  });

  it("deny propagates the full deny_reason (reason and Hint) into the synthetic text", async () => {
    process.env.FAKE_STOP_MODE = "deny";
    clearLog();
    const s = await setup();
    await s.idleHooks[0]({ sessionID: ROOT_SID });
    expect(s.synthetics.length).toBe(1);
    const synthetic = s.synthetics[0];
    expect(synthetic.metadata).toEqual({ source: "hkit", rule_id: "HG-STOP-NO-RECEIPT" });
    const text = String(synthetic.text);
    // The stderr reason is the full deny_reason: "[hkit <rule>] <reason> | Hint: <remediation>".
    expect(text).toContain("[hkit HG-STOP-NO-RECEIPT] no receipt after stop | Hint: run `hkit verify --diff`");
    expect(text).toContain("no receipt after stop");
    expect(text).toContain("Hint: run `hkit verify --diff`");
    // The trimmed stderr reason wins over STOP_FALLBACK.
    expect(text).not.toContain("HG-STOP-NO-RECEIPT: run `hkit verify --diff` and fix any failures before finishing.");
    await s.dispose();
  });

  it("ignore background and non-root child sessions", async () => {
    process.env.FAKE_STOP_MODE = "deny";
    clearLog();
    const s = await setup();
    await s.idleHooks[0]({ sessionID: ROOT_SID, background: true });
    await s.idleHooks[0]({ sessionID: "child_session" });
    expect(stopCalls().length).toBe(0);
    expect(s.synthetics.length).toBe(0);
    await s.dispose();
  });

  it("allow emits no synthetic message", async () => {
    process.env.FAKE_STOP_MODE = "";
    clearLog();
    const s = await setup();
    await s.idleHooks[0]({ sessionID: ROOT_SID });
    expect(s.synthetics.length).toBe(0);
    await s.dispose();
  });

  it("HG-STOP-UNSATISFIED allow marks the root span in exported telemetry", async () => {
    process.env.FAKE_STOP_MODE = "unsatisfied";
    clearLog();
    const prevJsonl = process.env.HKIT_OTEL_JSONL;
    const thisJsonl = join(tmp, "trace-unsat.jsonl");
    process.env.HKIT_OTEL_JSONL = thisJsonl;
    try {
      const s = await setup();
      await s.idleHooks[0]({ sessionID: ROOT_SID });
      await s.dispose();
      const line = readFileSync(thisJsonl, "utf8").trim().split("\n").pop()!;
      const spans = JSON.parse(line).resourceSpans[0].scopeSpans[0].spans as {
        name: string;
        attributes: { key: string; value: { stringValue?: string } }[];
      }[];
      const root = spans.find((x) => x.name === "agent.task")!;
      const marker = root.attributes.find((a) => a.key === "hkit.stop_unsatisfied");
      expect(marker?.value.stringValue).toBe("true");
      expect(s.synthetics.length).toBe(0);
    } finally {
      process.env.HKIT_OTEL_JSONL = prevJsonl;
    }
  });

  it("passive fallback calls stop exactly once on shutdown when no idle hook", async () => {
    process.env.FAKE_STOP_MODE = "";
    clearLog();
    const s = await setup({ withIdleHook: false });
    expect(s.idleHooks.length).toBe(0);
    await s.dispose();
    expect(stopCalls().length).toBe(1);
    expect(s.synthetics.length).toBe(0);
  });

  it("delta export resumes after idle without re-emitting the initial llm.call span", async () => {
    process.env.FAKE_STOP_MODE = "";
    clearLog();
    const prevJsonl = process.env.HKIT_OTEL_JSONL;
    const thisJsonl = join(tmp, "trace-resume.jsonl");
    process.env.HKIT_OTEL_JSONL = thisJsonl;
    type ExportedSpan = { name: string; endTimeUnixNano: string; attributes: { key: string; value: { intValue?: string } }[] };
    const spansOf = (line: string): ExportedSpan[] =>
      (JSON.parse(line) as { resourceSpans: { scopeSpans: { spans: ExportedSpan[] }[] }[] }).resourceSpans[0].scopeSpans[0].spans;
    const intOf = (s: ExportedSpan, key: string) => s.attributes.find((a) => a.key === key)?.value.intValue;
    try {
      const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
      let resumeReady: (() => void) | null = null;
      const canResume = new Promise<void>((resolve) => { resumeReady = resolve; });
      let streamDoneResolve: (() => void) | null = null;
      const streamDone = new Promise<void>((resolve) => { streamDoneResolve = resolve; });
      const dispose = await mod.default.setup({
        directory: REPO_ROOT,
        event: { subscribe: async function* () {
          yield { type: "message.updated", data: { info: { id: "msg_first", role: "assistant", modelID: "m", tokens: { input: 100, output: 10 } } } };
          yield { type: "session.idle", data: { sessionID: ROOT_SID } };
          await canResume;
          yield { type: "message.updated", data: { info: { id: "msg_next", role: "assistant", modelID: "m", tokens: { input: 200, output: 20 } } } };
          yield { type: "session.idle", data: { sessionID: ROOT_SID } };
          streamDoneResolve?.();
        } },
      });
      // Wait for the first idle to finish and write its export line.
      for (let i = 0; i < 50; i++) {
        try { if (readFileSync(thisJsonl, "utf8").trim().split("\n").length >= 1) break; } catch { /* not written yet */ }
        await new Promise((r) => setTimeout(r, 10));
      }
      resumeReady?.();
      await streamDone;
      await dispose();
      const lines = readFileSync(thisJsonl, "utf8").trim().split("\n");
      expect(lines.length).toBe(2);
      const first = spansOf(lines[0]);
      expect(first.map((s) => s.name).sort()).toEqual(["agent.task", "llm.call"]);
      expect(intOf(first.find((s) => s.name === "llm.call")!, "gen_ai.usage.input_tokens")).toBe("100");
      const second = spansOf(lines[1]);
      expect(second.some((s) => s.name === "agent.task")).toBe(true); // reopened root span
      const resumedLlm = second.filter((s) => s.name === "llm.call");
      expect(resumedLlm.length).toBe(1);
      expect(intOf(resumedLlm[0], "gen_ai.usage.input_tokens")).toBe("200");
      expect(second.some((s) => intOf(s, "gen_ai.usage.input_tokens") === "100")).toBe(false); // no duplicate
      const firstRoot = first.find((s) => s.name === "agent.task")!;
      const secondRoot = second.find((s) => s.name === "agent.task")!;
      expect(BigInt(secondRoot.endTimeUnixNano) >= BigInt(firstRoot.endTimeUnixNano)).toBe(true);
    } finally {
      process.env.HKIT_OTEL_JSONL = prevJsonl;
    }
  });

  it("load-once guard suppresses a duplicate plugin copy for the same directory", async () => {
    const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
    const firstHooks = new Map<string, Handler>(), secondHooks = new Map<string, Handler>();
    const register = (map: Map<string, Handler>) => (name: string, fn: Handler) => { map.set(name, fn); return {}; };
    const first = await mod.default.setup({ directory: REPO_ROOT, tool: { hook: register(firstHooks) }, event: { subscribe: async function* () {} } });
    const second = await mod.default.setup({ directory: REPO_ROOT, tool: { hook: register(secondHooks) }, event: { subscribe: async function* () {} } });
    expect(firstHooks.size).toBe(2);
    expect(secondHooks.size).toBe(0);
    await first();
    await second();
  });

  // SPEC-H26:AC-7
  it("pre and stop opt into auto-verify while post does not", async () => {
    process.env.FAKE_STOP_MODE = "";
    clearLog();
    const s = await setup();
    await s.toolHooks.get("execute.before")!({ id: "call-1", tool: "bash", sessionID: ROOT_SID, input: {} });
    await s.toolHooks.get("execute.after")!({ id: "call-1", tool: "bash", sessionID: ROOT_SID, output: "ok" });
    await s.idleHooks[0]({ sessionID: ROOT_SID });
    const calls = readFileSync(logPath, "utf8").trim().split("\n");
    expect(calls.some((l) => l.startsWith("pre auto=1 "))).toBe(true);
    expect(calls.some((l) => l.startsWith("post auto= "))).toBe(true);
    expect(calls.some((l) => l.startsWith("stop auto=1 "))).toBe(true);
    await s.dispose();
  });
});
