import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { randomBytes } from "node:crypto";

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

type HookResult = { block: boolean; reason?: string; context?: string };

function runHkit(args: string[], payload: unknown): HookResult {
  const hkitBin = (process.env.HKIT_BIN || "").trim() || "hkit";
  const isPost = args[0] === "hook" && args[1] === "post";
  const options: Parameters<typeof execFileSync>[2] = {
    input: JSON.stringify(payload),
    stdio: ["pipe", "pipe", "pipe"],
  };
  // Post hooks are advisory: never stall the Pi turn on a slow JIT refresh.
  if (isPost) options.timeout = 3_000;
  let stdout = "";
  try {
    stdout = String(execFileSync(hkitBin, args, options) ?? "");
  } catch (err: unknown) {
    if (isPost) return { block: false };
    const stderr = (err as { stderr?: Buffer })?.stderr?.toString("utf8")?.trim();
    return { block: true, reason: stderr || `hkit ${args.join(" ")} denied (exit 2)` };
  }
  if (!isPost || !stdout.trim()) return { block: false };
  try {
    const parsed = JSON.parse(stdout) as { hookSpecificOutput?: { additionalContext?: unknown } } | null;
    const context = parsed?.hookSpecificOutput?.additionalContext;
    return typeof context === "string" ? { block: false, context } : { block: false };
  } catch {
    return { block: false };
  }
}

function contentText(content: unknown): string {
  if (typeof content === "string") return content;
  if (!Array.isArray(content)) return "";
  return content
    .map((item) => (item && typeof item === "object" && "text" in item ? String((item as { text: unknown }).text) : ""))
    .join("\n");
}

// --- WS3b: OpenTelemetry instrumentation -------------------------------------------------------
// The Pi runtime does not ship @opentelemetry/api to extensions, so spans are emitted directly as
// OTLP/HTTP JSON. Export and context extraction are strictly best-effort: a broken collector, a
// malformed TRACEPARENT or a missing env var must never change the hook decision or fail the turn.

type AttrValue = string | number | boolean | string[];
type SpanEvent = { name: string; attributes: Record<string, AttrValue> };
type Span = {
  name: string;
  kind: number; // OTLP SpanKind: 1 = internal
  traceId: string;
  spanId: string;
  parentSpanId: string;
  startTimeUnixNano: string;
  endTimeUnixNano: string;
  attributes: Record<string, AttrValue>;
  events: SpanEvent[];
};

const nowNanos = () => String(BigInt(Date.now()) * 1_000_000n);
const hex = (bytes: number) => randomBytes(bytes).toString("hex");

function parseTraceparent(raw: string | undefined): { traceId: string; spanId: string; flags: number } | null {
  if (!raw) return null;
  const parts = raw.trim().split("-");
  if (parts.length < 4 || parts[0] !== "00" || parts[1].length !== 32 || parts[2].length !== 16) return null;
  if (!/^[0-9a-f]{32}$/i.test(parts[1]) || !/^[0-9a-f]{16}$/i.test(parts[2])) return null;
  const flags = Number.parseInt(parts[3], 16);
  return { traceId: parts[1].toLowerCase(), spanId: parts[2].toLowerCase(), flags: Number.isFinite(flags) ? flags : 1 };
}

function tracestateWithAgent(): string {
  // hkit run start seeds `orcarun`, `orcawt` and `orcaagent` (short W3C keys); keep them verbatim
  // while making sure this adapter identifies itself even when the seed predates WS3b.
  const base = (process.env.TRACESTATE || "").trim();
  const parts = base.split(",").map((p) => p.trim()).filter(Boolean);
  const hasAgent = parts.some((p) => p.startsWith("orcaagent="));
  const agent = (process.env.ORCA_AGENT || "pi").trim();
  if (!hasAgent && agent) parts.push(`orcaagent=${agent}`);
  return parts.slice(0, 32).join(",");
}

function tracestateValue(key: string): string {
  const base = (process.env.TRACESTATE || "").trim();
  for (const part of base.split(",")) {
    const [k, v] = part.trim().split("=", 2);
    if (k === key && v) return v.trim();
  }
  return "";
}

function anyAttr(ev: Record<string, unknown>, names: string[]): string | undefined {
  for (const name of names) {
    const value = ev[name];
    if (typeof value === "string" && value.trim()) return value;
    if (typeof value === "number") return String(value);
  }
  return undefined;
}

class PiTracer {
  private readonly traceId: string;
  private readonly parentSpanId: string;
  private readonly flags: number;
  private readonly tracestate: string;
  private readonly runRootSpanId: string;
  private readonly spans: Span[] = [];
  private agentEnded = false;
  private readonly endpoint: string;
  private readonly jsonl: string | undefined;

  constructor() {
    const seed = parseTraceparent(process.env.TRACEPARENT);
    this.traceId = seed?.traceId ?? hex(16);
    this.parentSpanId = seed?.spanId ?? "0000000000000000";
    this.flags = seed?.flags ?? 1;
    this.tracestate = tracestateWithAgent();
    this.agentEnded = false;
    this.endpoint = (process.env.OTEL_EXPORTER_OTLP_TRACES_ENDPOINT || "http://localhost:4318/v1/traces").trim();
    const jsonl = (process.env.HKIT_OTEL_JSONL || "").trim();
    this.jsonl = jsonl || undefined;
    // The `agent.run` span is the turn root: one per Pi agent lifecycle, parented to the hkit seed.
    this.runRootSpanId = this.start("agent.run", 1, this.parentSpanId, this.runAttributes());
  }

  private runAttributes(): Record<string, AttrValue> {
    const attrs: Record<string, AttrValue> = {
      "orca.agent": (process.env.ORCA_AGENT || "pi").trim(),
      "orca.run_id": (process.env.ORCA_RUN_ID || "").trim(),
      "orca.workspace_id": (process.env.ORCA_WORKSPACE_ID || "").trim(),
      "service.name": "agent.pi",
      "copilot.turn": "copilot.turn",
    };
    const sessionId = (process.env.ORCA_AGENT_SESSION_ID || "").trim() || tracestateValue("orcasess");
    if (sessionId) attrs["orca.session_id"] = sessionId;
    for (const [key, value] of Object.entries(attrs)) if (!value) delete attrs[key];
    return attrs;
  }

  private start(name: string, kind: number, parentSpanId: string, attributes: Record<string, AttrValue>): string {
    const spanId = hex(8);
    this.spans.push({
      name,
      kind,
      traceId: this.traceId,
      spanId,
      parentSpanId,
      startTimeUnixNano: nowNanos(),
      endTimeUnixNano: nowNanos(),
      attributes: { ...attributes },
      events: [],
    });
    return spanId;
  }

  private find(spanId: string): Span | undefined {
    return this.spans.find((s) => s.spanId === spanId);
  }

  private add(spanId: string, event: SpanEvent): void {
    this.find(spanId)?.events.push(event);
  }

  addDecision(spanId: string, decision: "allow" | "deny"): void {
    this.add(spanId, { name: "hook.pre", attributes: { "hkit.decision": decision } });
  }

  private set(spanId: string, attributes: Record<string, AttrValue>): void {
    const span = this.find(spanId);
    if (span) Object.assign(span.attributes, attributes);
  }

  /** Begin a `tool.call` span for one Pi tool invocation; its id is remembered for the result hook. */
  toolCall(ev: Record<string, unknown>): { spanId: string; decision: string } {
    const tool = String(ev.toolName ?? "unknown");
    const lower = tool.toLowerCase();
    const args = (ev.input && typeof ev.input === "object" ? ev.input : {}) as Record<string, unknown>;
    const attrs: Record<string, AttrValue> = {
      "code.function": tool,
      "code.namespace": "agent.tools",
      "hkit.phase": "pre",
      "tool.error": "",
    };
    if (lower === "read" || lower === "view_file") {
      attrs["hkit.read_mode"] =
        (args.limit !== undefined && args.limit !== null) || (typeof args.offset === "number" && args.offset > 0)
          ? "range"
          : "full";
    }
    const spanId = this.start("tool.call", 1, this.runRootSpanId, attrs);
    for (const key of ["customer.id", "approval.id", "conversation.id", "turn.id"] as const) {
      const value = anyAttr(ev, [key, key.replace(".", "_"), key.split(".")[1]]);
      if (value) this.set(spanId, { [key]: value });
    }
    return { spanId, decision: "pending" };
  }

  toolResult(spanId: string, ev: Record<string, unknown>, hint?: { claimed: boolean; delivered: boolean }): void {
    const isError = Boolean(ev.isError);
    this.set(spanId, {
      "hkit.phase": "post",
      "tool.error": isError ? String(ev.content ?? "tool error").slice(0, 200) : "",
      ...(hint ? { "hkit.hint_claimed": String(hint.claimed), "hkit.hint_delivered": String(hint.delivered) } : {}),
    });
    this.add(spanId, {
      name: "hook.post",
      attributes: { "hkit.circuit_breaker": isError ? "recorded" : "reset" },
    });
    const span = this.find(spanId);
    if (span) span.endTimeUnixNano = nowNanos();
  }

  /** End the turn root and export every span of this run, once. */
  finish(): void {
    if (this.agentEnded) return;
    this.agentEnded = true;
    const root = this.find(this.runRootSpanId);
    if (root) root.endTimeUnixNano = nowNanos();
    this.export();
  }

  private payload(): string {
    const spans = this.spans.map((s) => ({
      name: s.name,
      traceId: s.traceId,
      spanId: s.spanId,
      parentSpanId: s.parentSpanId,
      kind: s.kind,
      flags: this.flags,
      startTimeUnixNano: s.startTimeUnixNano,
      endTimeUnixNano: s.endTimeUnixNano,
      attributes: Object.entries(s.attributes).map(([key, value]) => ({
        key,
        value: Array.isArray(value) ? { arrayValue: { values: value.map((v) => ({ stringValue: v })) } }
          : typeof value === "number" ? { intValue: String(value) }
          : typeof value === "boolean" ? { boolValue: value }
          : { stringValue: value },
      })),
      events: s.events.map((e) => ({
        name: e.name,
        timeUnixNano: nowNanos(),
        attributes: Object.entries(e.attributes).map(([key, value]) => ({
          key,
          value: { stringValue: String(value) },
        })),
      })),
      status: { code: 0 },
    }));
    const resourceAttrs = Object.entries(this.runAttributes()).map(([key, value]) => ({
      key,
      value: { stringValue: value },
    }));
    if (this.tracestate) resourceAttrs.push({ key: "w3c.tracestate", value: { stringValue: this.tracestate } });
    return JSON.stringify({
      resourceSpans: [
        {
          resource: { attributes: resourceAttrs },
          scopeSpans: [{ scope: { name: "agent.pi.ts" }, spans }],
        },
      ],
    });
  }

  private export(): void {
    const body = this.payload();
    if (this.jsonl) {
      try {
        mkdirSync(dirname(this.jsonl), { recursive: true });
        appendFileSync(this.jsonl, body + "\n", "utf8");
      } catch {
        // The JSONL mirror is optional; OTLP HTTP remains the primary sink.
      }
    }
    try {
      // Fire-and-forget: a dead collector must never block or fail the Pi turn.
      void fetch(this.endpoint, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body,
      }).catch(() => undefined);
    } catch {
      // Tracing is strictly best-effort.
    }
  }
}

export default function hkitExtension(pi: {
  on: (event: string, handler: (ev: Record<string, unknown>) => unknown) => void;
}) {
  const root = findHarnessRoot(process.cwd());
  let tracer: PiTracer | null = null;
  if (root) {
    try {
      tracer = new PiTracer();
    } catch {
      tracer = null;
    }
  }
  const toolSpans = new Map<string, string>();
  const hook = (phase: string, payload: unknown) => {
    if (!root) return { block: false };
    return runHkit(["hook", phase, "--repo", root, "--require-harness-yaml"], payload);
  };
  pi.on("tool_call", (ev) => {
    const res = hook("pre", { tool_name: ev.toolName, tool_input: ev.input ?? {} });
    try {
      if (tracer) {
        const started = tracer.toolCall(ev);
        toolSpans.set(String(ev.toolName ?? "unknown"), started.spanId);
        // The hook decision is available now; record it on hook.pre before the tool runs.
        tracer.addDecision(started.spanId, res.block ? "deny" : "allow");
      }
    } catch {
      // Never let telemetry change the hook outcome.
    }
    return res.block ? { block: true, reason: res.reason } : undefined;
  });
  pi.on("tool_result", (ev) => {
    const sessionId = ev.session_id ?? ev.sessionId;
    const postPayload: Record<string, unknown> = {
      tool_name: ev.toolName,
      tool_input: ev.input ?? {},
      tool_response: contentText(ev.content ?? null).slice(0, 8192),
      is_error: Boolean(ev.isError),
      content: ev.content ?? null,
    };
    if (typeof sessionId === "string" && sessionId) postPayload.session_id = sessionId;
    const res = hook("post", postPayload);
    const claimed = Boolean(res.context);
    const baseContent = Array.isArray(ev.content)
      ? ev.content
      : typeof ev.content === "string"
        ? [{ type: "text", text: ev.content }]
        : [];
    const delivered = claimed;
    try {
      const tool = String(ev.toolName ?? "unknown");
      const spanId = toolSpans.get(tool);
      if (tracer && spanId) tracer.toolResult(spanId, ev, { claimed, delivered });
      toolSpans.delete(tool);
    } catch {
      // Never let telemetry change the hook outcome.
    }
    if (res.context) {
      return {
        content: [...baseContent, { type: "text", text: res.context }],
      };
    }
    return res.block ? { block: true, reason: res.reason } : undefined;
  });
  pi.on("agent_end", () => {
    try {
      tracer?.finish();
    } catch {
      // Never let telemetry fail the turn.
    }
    const res = hook("stop", {});
    if (res.block) throw new Error(res.reason);
  });
}
