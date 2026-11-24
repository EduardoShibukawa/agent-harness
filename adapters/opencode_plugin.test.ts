/**
 * Contract tests for the opencode adapter's OTel instrumentation (WS3a).
 * Runs the plugin against a fake `hkit` binary and a temp HKIT_OTEL_JSONL file;
 * asserts the OTLP/JSON payload shape that `hkit run end` and `harness/eval.py`
 * consume. Run: node --experimental-strip-types --test adapters/opencode_plugin.test.ts
 */
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, writeFileSync, chmodSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test, before, after } from "node:test";

const REPO_ROOT = join(import.meta.dirname, "..");
const TRACEPARENT = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";

let tmp: string;
let jsonl: string;
let fakeHkit: string;

before(() => {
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

after(() => {
  rmSync(tmp, { recursive: true, force: true });
});

async function loadPlugin() {
  // Fresh module per test so HKIT_* env is honored.
  const mod = await import(`./opencode_plugin.ts?ts=${Date.now()}-${Math.random()}`);
  return mod.default as (ctx: { directory: string }) => Promise<Record<string, (input: never, output?: never) => unknown>>;
}

test("tool lifecycle emits OTLP spans correlated to the hkit TRACEPARENT", async () => {
  const factory = await loadPlugin();
  const plugin = await factory({ directory: REPO_ROOT });
  await plugin["tool.execute.before"]({ tool: "bash" } as never, { args: { command: "ls" } } as never);
  await plugin["tool.execute.after"]({ tool: "bash", error: undefined } as never, undefined as never);
  await plugin["session.idle"]({} as never, undefined as never);

  const lines = readFileSync(jsonl, "utf8").trim().split("\n");
  assert.equal(lines.length, 1);
  const payload = JSON.parse(lines[0]);
  const spans = payload.resourceSpans[0].scopeSpans[0].spans;
  const names = spans.map((s: { name: string }) => s.name).sort();
  assert.deepEqual(names, ["agent.task", "tool.call"]);

  const root = spans.find((s: { name: string }) => s.name === "agent.task");
  const tool = spans.find((s: { name: string }) => s.name === "tool.call");
  // Correlated to the incoming hkit TRACEPARENT (trace-id + parent span-id).
  assert.equal(root.traceId, "4bf92f3577b34da6a3ce929d0e0e4736");
  assert.equal(root.parentSpanId, "00f067aa0ba902b7");
  assert.equal(tool.traceId, root.traceId);
  assert.equal(tool.parentSpanId, root.spanId);
  // Attributes the eval pipeline relies on.
  const attr = (s: { attributes: { key: string; value: Record<string, string> }[] }, key: string) =>
    s.attributes.find((a) => a.key === key)?.value.stringValue;
  assert.equal(attr(tool, "code.function"), "bash");
  assert.equal(attr(tool, "hkit.phase"), "post");
  assert.equal(attr(tool, "hkit.error"), undefined, "no hkit.error attr on success (metrics counts presence)");
  const hookPre = tool.events.find((e: { name: string }) => e.name === "hook.pre");
  assert.equal(hookPre?.attributes.find((a: { key: string }) => a.key === "hkit.decision")?.value.stringValue, "allow");
  const hookPost = tool.events.find((e: { name: string }) => e.name === "hook.post");
  assert.equal(hookPost?.attributes.find((a: { key: string }) => a.key === "hkit.circuit_breaker")?.value.stringValue, "reset");
});

test("deny decision from the hkit hook is propagated and recorded", async () => {
  const factory = await loadPlugin();
  const plugin = await factory({ directory: REPO_ROOT });
  const res = (await plugin["tool.execute.before"](
    { tool: "bash" } as never,
    { args: { command: "deny_me" } } as never,
  )) as { block?: boolean; reason?: string } | undefined;
  assert.equal(res?.block, true);
  assert.match(res?.reason ?? "", /denied by policy/);
  await plugin["session.idle"]({} as never, undefined as never);
  const lines = readFileSync(jsonl, "utf8").trim().split("\n");
  const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans;
  const tool = spans.find((s: { name: string }) => s.name === "tool.call");
  const hookPre = tool.events.find((e: { name: string }) => e.name === "hook.pre");
  assert.equal(hookPre?.attributes.find((a: { key: string }) => a.key === "hkit.decision")?.value.stringValue, "deny");
});

test("missing TRACEPARENT + ORCA_AGENT_SESSION_ID seeds env via hkit run wrap", async () => {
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
    assert.equal(process.env.TRACEPARENT, TRACEPARENT);
    assert.equal(process.env.ORCA_RUN_ID, "wrap_test-sess");
    assert.match(process.env.HKIT_OTEL_JSONL ?? "", /wrap_test-sess\/trace\.otlp\.json$/);
    // The tracer must parent to the seeded TRACEPARENT.
    await plugin["tool.execute.before"]({ tool: "bash" } as never, { args: {} } as never);
    await plugin["session.idle"]({} as never, undefined as never);
    const lines = readFileSync(jsonl, "utf8").trim().split("\n");
    const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans;
    const root = spans.find((s: { name: string }) => s.name === "agent.task");
    assert.equal(root.traceId, "4bf92f3577b34da6a3ce929d0e0e4736");
    assert.equal(root.parentSpanId, "00f067aa0ba902b7");
  } finally {
    // Restore shared-test env (TRACEPARENT restored by the malformed test too).
    process.env.TRACEPARENT = TRACEPARENT;
    process.env.TRACESTATE = "orcarun=test-run,orcawt=test-wt,orcaagent=opencode";
    process.env.ORCA_RUN_ID = "test-run";
    delete process.env.ORCA_AGENT_SESSION_ID;
    process.env.HKIT_OTEL_JSONL = jsonl;
  }
});

test("malformed TRACEPARENT does not break the plugin (fresh trace ids)", async () => {
  process.env.TRACEPARENT = "garbage";
  const factory = await loadPlugin();
  const plugin = await factory({ directory: REPO_ROOT });
  await plugin["tool.execute.before"]({ tool: "bash" } as never, { args: {} } as never);
  await plugin["session.idle"]({} as never, undefined as never);
  const lines = readFileSync(jsonl, "utf8").trim().split("\n");
  const spans = JSON.parse(lines[lines.length - 1]).resourceSpans[0].scopeSpans[0].spans;
  assert.match(spans[0].traceId, /^[0-9a-f]{32}$/);
  process.env.TRACEPARENT = TRACEPARENT;
});

test("assistant message.updated events emit llm.call spans with token attrs", async () => {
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
  assert.equal(llm.length, 1, "one llm.call span per assistant message");
  const attr = (s: { attributes: { key: string; value: Record<string, string> }[] }, key: string) =>
    s.attributes.find((a) => a.key === key)?.value;
  const root = spans.find((s: { name: string }) => s.name === "agent.task");
  assert.equal(llm[0].traceId, root.traceId, "parented into the run trace");
  assert.equal(llm[0].parentSpanId, root.spanId);
  assert.equal(attr(llm[0], "gen_ai.usage.input_tokens").intValue, "150", "tokens refreshed by the last update");
  assert.equal(attr(llm[0], "gen_ai.usage.output_tokens").intValue, "60");
  assert.equal(attr(llm[0], "gen_ai.request.model").stringValue, "glm-5.3");
  assert.equal(attr(llm[0], "gen_ai.system").stringValue, "openai");
  assert.equal(attr(llm[0], "gen_ai.operation.name").stringValue, "chat");
  // No prompt/completion content in any attribute.
  const raw = JSON.stringify(payload);
  assert.ok(!raw.includes("msg_u") && !raw.includes("msg_x"));
});

test("agent.task span normalizes identity (orca.agent + gen_ai.system) and tool errors set hkit.error", async () => {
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
    assert.equal(attr(root, "orca.agent"), "centai");
    assert.equal(attr(root, "gen_ai.system"), "centai", "gen_ai.system follows the agent identity");
    const tool = spans.find((s: { name: string }) => s.name === "tool.call");
    assert.equal(attr(tool, "hkit.error"), "boom", "metrics.rs reads hkit.error for tool_calls_failed");
    assert.equal(attr(tool, "tool.error"), "boom");
  } finally {
    process.env.ORCA_AGENT = "opencode";
  }
});
