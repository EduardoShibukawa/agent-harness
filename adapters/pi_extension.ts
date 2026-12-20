import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { randomBytes } from "node:crypto";

/** A directory carries a harness contract via `.harness/config.yaml` or legacy `harness.yaml`. */
function hasHarnessConfig(dir: string): boolean {
  return existsSync(join(dir, ".harness", "config.yaml")) || existsSync(join(dir, "harness.yaml"));
}
/** Walk parent dirs to the nearest harness contract, stopping at the git root. */
function findHarnessRoot(start: string): string | null {
  let dir = start;
  while (true) {
    if (hasHarnessConfig(dir)) return dir;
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
  // A slow post JIT refresh must never stall the turn (3s); pre/stop stay fail-closed but bounded (5s).
  options.timeout = isPost ? 3_000 : 5_000;
  let stdout = "";
  try {
    stdout = String(execFileSync(hkitBin, args, options) ?? "");
  } catch (err: unknown) {
    const e = err as { status?: number; stderr?: Buffer };
    const stderr = e?.stderr?.toString("utf8")?.trim();
    // A post timeout/spawn error fails open; a real non-zero exit (e.g. HG-CIRCUIT-BREAKER-3X) surfaces the deny.
    if (isPost && typeof e?.status !== "number") return { block: false };
    return { block: true, reason: stderr || `hkit ${args.join(" ")} denied (exit ${e?.status ?? 2})` };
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

const asRecord = (v: unknown): Record<string, unknown> | undefined =>
  v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : undefined;
const nonNeg = (v: unknown): number | undefined =>
  typeof v === "number" && Number.isFinite(v) && v >= 0 ? v : undefined;

const MAX_TOOLING_GUARD_CONTINUES = 2;
const BRACKET_CALL_SHAPE_RE = /\[(?:Calling tool|Tool call):\s*[A-Za-z_][\w.-]*\s*\(/i;
const BARE_TOOL_TAG_LINE_RE = /(?:^|\n)[ \t]*<\/?(?:tool_call\b|function=|parameter=)/i;

function toolingFailureReason(text: string): string | null {
  if (!text) return null;
  if (
    text.includes("[MTPLX: this reply contained tool-call markup")
    || text.includes("[MTPLX: your reply included tool-call markup")
    || text.includes("could not be parsed into an executable call")
  ) {
    return (
      "[hkit tooling guard] Your previous assistant turn failed to emit an executable tool call "
      + "(suppressed malformed tool markup). Retry using a valid declared tool call with valid JSON arguments, "
      + "or finish with a clean verified summary without tool markup."
    );
  }
  const lowered = text.toLowerCase();
  const lastOpenTc = lowered.lastIndexOf("<tool_call");
  const lastCloseTc = lowered.lastIndexOf("</tool_call>");
  if (
    (lastOpenTc >= 0 && lastOpenTc > lastCloseTc)
    || BRACKET_CALL_SHAPE_RE.test(text)
    || BARE_TOOL_TAG_LINE_RE.test(text)
  ) {
    return (
      "[hkit tooling guard] Your previous assistant turn ended with raw or unclosed tool-call markup "
      + "instead of an executed tool call. Re-emit a valid declared tool call cleanly, "
      + "or provide a clean final response without raw tool markup."
    );
  }
  return null;
}

function lastAssistantMessageFromBoundary(ev: Record<string, unknown>): { text: string; hasToolCall: boolean } | null {
  const ctxPreview = asRecord(ev.context);
  const lists = [ctxPreview?.contextMessages, ctxPreview?.llmMessages];
  for (const list of lists) {
    if (!Array.isArray(list)) continue;
    for (let i = list.length - 1; i >= 0; i--) {
      const msg = asRecord(list[i]);
      if (msg?.role !== "assistant") continue;
      const content = msg.content;
      const hasToolCall = Array.isArray(content) && content.some((c) => asRecord(c)?.type === "toolCall");
      return { text: contentText(content), hasToolCall };
    }
  }
  return null;
}

// --- WS3b: OpenTelemetry instrumentation -------------------------------------------------------
// The Pi runtime does not ship @opentelemetry/api to extensions, so spans are emitted directly as
// OTLP/HTTP JSON. Export and context extraction are strictly best-effort: a broken collector, a
// malformed TRACEPARENT or a missing env var must never change the hook decision or fail the turn.

type AttrValue = string | number | boolean | string[];
type SpanEvent = { name: string; attributes: Record<string, AttrValue> };
type Span = {
  name: string;
  kind: number; // OTLP SpanKind: 1 = internal, 3 = client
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

function genAiSystem(agent: string): string {
  switch (agent) {
    case "centai": return "centai";
    case "qwen": return "ollama";
    case "dsh": return "deepseek";
    default: return "openai";
  }
}

type LlmExtraTokens = { reasoning?: number; cacheRead?: number; cacheWrite?: number };

class PiTracer {
  private readonly traceId: string;
  private readonly parentSpanId: string;
  private readonly flags: number;
  private readonly tracestate: string;
  private readonly runRootSpanId: string;
  private readonly spans: Span[] = [];
  // New spans and spans updated after an export are re-emitted on the next finish.
  private readonly llmSpans = new Map<string, string>();
  private readonly llmFinalized = new Set<string>();
  private readonly dirty = new Set<string>();
  private readonly endpoint: string;
  private readonly jsonl: string | undefined;
  private agentEnded = false;
  private exportedSpanCount = 0;

  constructor() {
    const seed = parseTraceparent(process.env.TRACEPARENT);
    this.traceId = seed?.traceId ?? hex(16);
    this.parentSpanId = seed?.spanId ?? "0000000000000000";
    this.flags = seed?.flags ?? 1;
    this.tracestate = tracestateWithAgent();
    this.endpoint = (process.env.OTEL_EXPORTER_OTLP_TRACES_ENDPOINT || "http://localhost:4318/v1/traces").trim();
    const jsonl = (process.env.HKIT_OTEL_JSONL || "").trim();
    this.jsonl = jsonl || undefined;
    // The `agent.task` span is the turn root (matches correlate.rs), parented to the hkit seed.
    this.runRootSpanId = this.start("agent.task", 1, this.parentSpanId, this.runAttributes());
  }

  private runAttributes(): Record<string, AttrValue> {
    const agent = (process.env.ORCA_AGENT || "pi").trim();
    const attrs: Record<string, AttrValue> = {
      "orca.agent": agent,
      "gen_ai.system": genAiSystem(agent),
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

  private markDirty(spanId: string): void { this.dirty.add(spanId); }

  private start(name: string, kind: number, parentSpanId: string, attributes: Record<string, AttrValue>): string {
    const spanId = hex(8);
    const now = nowNanos();
    this.spans.push({
      name, kind, traceId: this.traceId, spanId, parentSpanId,
      startTimeUnixNano: now, endTimeUnixNano: now, attributes: { ...attributes }, events: [],
    });
    this.markDirty(spanId);
    return spanId;
  }

  private find(spanId: string): Span | undefined { return this.spans.find((s) => s.spanId === spanId); }

  // A new turn reopens the root so the next finish stamps a fresh end time.
  resume(): void {
    if (!this.agentEnded) return;
    this.agentEnded = false;
    const root = this.find(this.runRootSpanId);
    if (root) { root.endTimeUnixNano = root.startTimeUnixNano; this.markDirty(root.spanId); }
  }

  /** Create/update a `llm.call` span (metadata only, never prompt/completion content). */
  llmUsage(responseId: string, model: string, input: number, output: number, extra?: LlmExtraTokens): void {
    const attrs: Record<string, AttrValue> = {
      "gen_ai.system": genAiSystem((process.env.ORCA_AGENT || "pi").trim()),
      "gen_ai.operation.name": "chat",
      "gen_ai.usage.input_tokens": input,
      "gen_ai.usage.output_tokens": output,
    };
    if (model && model !== "unknown") attrs["gen_ai.request.model"] = model;
    if (extra?.reasoning !== undefined) attrs["gen_ai.usage.reasoning_tokens"] = extra.reasoning;
    if (extra?.cacheRead !== undefined) attrs["gen_ai.usage.cache_read.input_tokens"] = extra.cacheRead;
    if (extra?.cacheWrite !== undefined) attrs["gen_ai.usage.cache_creation.input_tokens"] = extra.cacheWrite;
    const existing = this.llmSpans.get(responseId);
    if (!existing) {
      this.llmSpans.set(responseId, this.start("llm.call", 3, this.runRootSpanId, attrs));
      return;
    }
    const span = this.find(existing);
    if (!span) return;
    Object.assign(span.attributes, attrs);
    span.endTimeUnixNano = nowNanos();
    this.llmFinalized.delete(existing);
    this.markDirty(existing);
  }

  finishLlmSpan(messageId: string): void {
    const span = this.find(this.llmSpans.get(messageId) ?? "");
    if (span) { span.endTimeUnixNano = nowNanos(); this.llmFinalized.add(span.spanId); this.markDirty(span.spanId); }
  }

  /** End the turn root and export spans added or updated since the previous finish, once. */
  finish(): void {
    if (this.agentEnded) return;
    this.agentEnded = true;
    const root = this.find(this.runRootSpanId);
    if (root) { root.endTimeUnixNano = nowNanos(); this.markDirty(root.spanId); }
    for (const spanId of this.llmSpans.values()) {
      if (this.llmFinalized.has(spanId)) continue;
      const span = this.find(spanId);
      if (span) { span.endTimeUnixNano = nowNanos(); this.llmFinalized.add(spanId); this.markDirty(spanId); }
    }
    this.export();
  }

  private payload(include?: (span: Span) => boolean): string {
    const spans = this.spans.filter((s) => !include || include(s)).map((s) => ({
      name: s.name, traceId: s.traceId, spanId: s.spanId, parentSpanId: s.parentSpanId, kind: s.kind, flags: this.flags,
      startTimeUnixNano: s.startTimeUnixNano, endTimeUnixNano: s.endTimeUnixNano,
      attributes: Object.entries(s.attributes).map(([key, value]) => ({
        key,
        value: Array.isArray(value) ? { arrayValue: { values: value.map((v) => ({ stringValue: v })) } }
          : typeof value === "number" ? { intValue: String(value) }
          : typeof value === "boolean" ? { boolValue: value }
          : { stringValue: value },
      })),
      events: s.events.map((e) => ({
        name: e.name, timeUnixNano: nowNanos(),
        attributes: Object.entries(e.attributes).map(([key, value]) => ({ key, value: { stringValue: String(value) } })),
      })),
      status: { code: 0 },
    }));
    const resourceAttrs = Object.entries(this.runAttributes()).map(([key, value]) => ({ key, value: { stringValue: value } }));
    if (this.tracestate) resourceAttrs.push({ key: "w3c.tracestate", value: { stringValue: this.tracestate } });
    return JSON.stringify({
      resourceSpans: [{ resource: { attributes: resourceAttrs }, scopeSpans: [{ scope: { name: "agent.pi.ts" }, spans }] }],
    });
  }

  private export(): void {
    const changed = new Set(this.dirty);
    for (let i = this.exportedSpanCount; i < this.spans.length; i++) changed.add(this.spans[i]!.spanId);
    if (!changed.size) return;
    const body = this.payload((s) => changed.has(s.spanId));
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
      void fetch(this.endpoint, { method: "POST", headers: { "content-type": "application/json" }, body })
        .catch(() => undefined);
    } catch {
      // Tracing is strictly best-effort.
    }
    this.exportedSpanCount = this.spans.length;
    this.dirty.clear();
  }
}

const HKIT_LOAD_GUARD = "__hkitPiLoaded";
const HKIT_EXT_VERSION = "s3";
/** Claim initialization once; a duplicate copy (repo-local vs user-level) is suppressed. */
function claimLoad(): boolean {
  const g = globalThis as typeof globalThis & { [HKIT_LOAD_GUARD]?: string };
  if (g[HKIT_LOAD_GUARD] === HKIT_EXT_VERSION) return false;
  g[HKIT_LOAD_GUARD] = HKIT_EXT_VERSION;
  return true;
}

type PiContext = {
  sessionManager?: { getSessionId?: () => string | undefined };
  model?: { provider?: string; id?: string; contextWindow?: number };
  getContextUsage?: () => { tokens: number | null; contextWindow?: number } | undefined;
};
type PiHandler = (ev: Record<string, unknown>, ctx?: PiContext) => unknown;

export default function hkitExtension(pi: { on: (event: string, handler: PiHandler) => void }) {
  if (!claimLoad()) return; // a second `.pi/extensions/hkit.ts` copy must not double-fire hooks.
  const root = findHarnessRoot(process.cwd());
  let tracer: PiTracer | null = null;
  if (root) {
    try { tracer = new PiTracer(); } catch { tracer = null; }
  }
  const sessionId = (ev: Record<string, unknown>, ctx?: PiContext): string | undefined =>
    ctx?.sessionManager?.getSessionId?.()
    ?? (typeof ev.session_id === "string" ? ev.session_id : undefined)
    ?? (typeof ev.sessionId === "string" ? ev.sessionId : undefined);
  const callId = (ev: Record<string, unknown>): string | undefined => {
    const value = ev.toolCallId ?? ev.callID ?? asRecord(ev.toolCall)?.id;
    return typeof value === "string" && value ? value : undefined;
  };
  const hook = (phase: string, payload: unknown): HookResult =>
    root ? runHkit(["hook", phase, "--repo", root, "--require-harness-yaml"], payload) : { block: false };

  let lastAssistantText: string | null = null;
  let lastAssistantHasToolCall = false;
  let toolingGuardCount = 0;
  const lastInBySess = new Map<string, number>();
  const lastModelBySess = new Map<string, string>();
  const lastWindowBySess = new Map<string, number>();

  const captureAssistantMessage = (ev: Record<string, unknown>) => {
    const msg = asRecord(ev.message);
    if (msg?.role !== "assistant") return;
    const content = msg.content;
    lastAssistantHasToolCall = Array.isArray(content)
      && content.some((item) => asRecord(item)?.type === "toolCall");
    lastAssistantText = contentText(content);
    if (lastAssistantHasToolCall || (lastAssistantText && !toolingFailureReason(lastAssistantText))) {
      toolingGuardCount = 0;
    }
  };

  pi.on("turn_start", () => { try { tracer?.resume(); } catch { /* telemetry only */ } });

  pi.on("tool_call", (ev, ctx) => {
    const sid = sessionId(ev, ctx);
    const cid = callId(ev);
    const res = hook("pre", {
      tool_name: ev.toolName,
      tool_input: ev.input ?? {},
      ...(sid ? { session_id: sid } : {}),
      ...(cid ? { toolCallId: cid, tool_use_id: cid } : {}),
    });
    return res.block ? { block: true, reason: res.reason } : undefined;
  });

  pi.on("tool_result", (ev, ctx) => {
    const sid = sessionId(ev, ctx);
    const cid = callId(ev);
    const key = sid ?? "__root";
    let contextTokens: number | undefined;
    let contextModel: string | undefined;
    let contextWindow: number | undefined;
    const ctxUsage = ctx?.getContextUsage?.();
    if (ctxUsage && typeof ctxUsage.tokens === "number" && ctxUsage.tokens > 0) {
      contextTokens = ctxUsage.tokens;
      if (typeof ctxUsage.contextWindow === "number" && Number.isInteger(ctxUsage.contextWindow) && ctxUsage.contextWindow > 0) {
        contextWindow = ctxUsage.contextWindow;
      }
      if (ctx?.model?.provider && ctx?.model?.id) {
        contextModel = `${ctx.model.provider}/${ctx.model.id}`;
      }
    } else {
      contextTokens = lastInBySess.get(key);
      contextModel = lastModelBySess.get(key);
      contextWindow = lastWindowBySess.get(key);
    }
    const res = hook("post", {
      tool_name: ev.toolName,
      tool_input: ev.input ?? {},
      tool_response: contentText(ev.content ?? null).slice(0, 8192),
      is_error: Boolean(ev.isError),
      content: ev.content ?? null,
      ...(sid ? { session_id: sid } : {}),
      ...(cid ? { toolCallId: cid, tool_use_id: cid } : {}),
      ...(contextTokens !== undefined ? { context_tokens: contextTokens } : {}),
      ...(contextModel ? { context_model: contextModel } : {}),
      ...(contextWindow !== undefined ? { context_window: contextWindow } : {}),
    });
    if (res.block) return { block: true, reason: res.reason };
    if (res.context) {
      const baseContent = Array.isArray(ev.content)
        ? ev.content
        : typeof ev.content === "string" ? [{ type: "text", text: ev.content }] : [];
      return { content: [...baseContent, { type: "text", text: res.context }] };
    }
    return undefined;
  });

  pi.on("message_end", (ev, ctx) => {
    try { captureAssistantMessage(ev); } catch { /* Best-effort guard state */ }
    try {
      tracer?.resume();
      const msg = asRecord(ev.message);
      if (msg?.role !== "assistant") return;
      const stopReason = typeof msg.stopReason === "string" ? msg.stopReason : undefined;
      const key = sessionId(ev, ctx) ?? "__root";
      const usage = asRecord(msg.usage);
      if (stopReason !== "error" && stopReason !== "aborted") {
        if (usage && typeof usage.input === "number" && typeof usage.output === "number") {
          const cacheRead = nonNeg(usage.cacheRead) ?? 0;
          const cacheWrite = nonNeg(usage.cacheWrite) ?? 0;
          const tokens = usage.input + cacheRead + cacheWrite;
          if (tokens > 0) lastInBySess.set(key, tokens);
        }
        const provider = (msg.provider ?? ctx?.model?.provider) as string | undefined;
        const id = (msg.model ?? ctx?.model?.id) as string | undefined;
        if (provider && id && provider !== "unknown" && id !== "unknown") {
          lastModelBySess.set(key, `${provider}/${id}`);
        }
        const window = ctx?.model?.contextWindow;
        if (typeof window === "number" && Number.isInteger(window) && window > 0) {
          lastWindowBySess.set(key, window);
        }
      }
      if (!tracer) return;
      if (!usage || typeof usage.input !== "number" || typeof usage.output !== "number") return;
      const responseId = String(msg.responseId ?? msg.id ?? "");
      if (!responseId) return;
      tracer.llmUsage(responseId, String(msg.model ?? "unknown"), usage.input, usage.output, {
        reasoning: nonNeg(usage.reasoning), cacheRead: nonNeg(usage.cacheRead), cacheWrite: nonNeg(usage.cacheWrite),
      });
      tracer.finishLlmSpan(responseId);
    } catch { /* Never let telemetry change the turn. */ }
  });

  pi.on("turn_end", (ev) => {
    try { captureAssistantMessage(ev); } catch { /* Best-effort guard state */ }
    try {
      const msg = asRecord(ev.message);
      const id = String(msg?.responseId ?? msg?.id ?? "");
      if (id) tracer?.finishLlmSpan(id);
    } catch { /* Never let telemetry change the turn. */ }
  });

  pi.on("session_compact", (_ev, ctx) => {
    const sid = ctx?.sessionManager?.getSessionId?.();
    const key = sid ?? "__root";
    lastInBySess.delete(key);
    lastModelBySess.delete(key);
    lastWindowBySess.delete(key);
    hook("post", { event: "session.compacted", compaction: true, session_id: sid });
  });

  pi.on("agent_before_settle", (ev, ctx) => {
    const res = hook("stop", { session_id: ctx?.sessionManager?.getSessionId?.(), require_dirty: true });
    if (res.block) {
      return {
        entries: [
          ...(Array.isArray(ev.entries) ? ev.entries : []),
          { type: "custom_message", customType: "hkit-stop-gate", content: res.reason, display: false },
        ],
        continue: true,
      };
    }
    if (ev.outcome !== "aborted" && toolingGuardCount < MAX_TOOLING_GUARD_CONTINUES) {
      const fromBoundary = lastAssistantMessageFromBoundary(ev);
      const hasToolCall = fromBoundary ? fromBoundary.hasToolCall : lastAssistantHasToolCall;
      const assistantText = fromBoundary ? fromBoundary.text : (lastAssistantText ?? "");
      const defectReason = !hasToolCall ? toolingFailureReason(assistantText) : null;
      if (defectReason) {
        toolingGuardCount += 1;
        return {
          entries: [
            ...(Array.isArray(ev.entries) ? ev.entries : []),
            { type: "custom_message", customType: "hkit-tooling-guard", content: defectReason, display: false },
          ],
          continue: true,
        };
      }
    }
    return undefined;
  });

  pi.on("agent_settled", () => {
    toolingGuardCount = 0;
    lastAssistantText = null;
    lastAssistantHasToolCall = false;
    try { tracer?.finish(); } catch { /* Never let telemetry fail the turn. */ }
  });
}
