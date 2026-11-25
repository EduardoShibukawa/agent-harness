import { execFileSync, type ExecFileSyncOptions } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, readFileSync, statSync } from "node:fs";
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

const HKIT_BIN = (process.env.HKIT_BIN || "hkit").trim();

/** Derive TRACEPARENT from ORCA_AGENT_SESSION_ID via `hkit run wrap` so the tracer parents to the hkit root span; best-effort. */
function seedTraceEnv(): void {
  const sessionId = (process.env.ORCA_AGENT_SESSION_ID || "").trim();
  if (!sessionId || (process.env.TRACEPARENT || "").trim()) return;
  let stdout: string;
  try {
    stdout = execFileSync(HKIT_BIN, ["run", "wrap", "--", "true"], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], timeout: 30_000 });
  } catch {
    return;
  }
  const output = stdout.match(/(?:^|\s)output=(\S+)/)?.[1];
  if (!output) return;
  try {
    const meta = JSON.parse(readFileSync(join(output, "meta.json"), "utf8")) as Record<string, string>;
    if (!meta.traceparent || !meta.trace_id) return;
    process.env.TRACEPARENT = meta.traceparent;
    process.env.TRACESTATE = meta.tracestate || "";
    process.env.HKIT_OTEL_JSONL = join(output, "trace.otlp.json");
    process.env.ORCA_RUN_ID = meta.run_id || `wrap_${sessionId}`;
    process.env.ORCA_AGENT = meta.agent || "opencode";
    process.env.ORCA_WORKSPACE_ID = meta.worktree || ".";
  } catch {
    // Meta missing/unreadable: fail open, session runs unseeded.
  }
}

type HookResult = { block: boolean; reason?: string; context?: string; ruleId?: string };
const STOP_UNSATISFIED = "HG-STOP-UNSATISFIED";
const STOP_FALLBACK = "HG-STOP-NO-RECEIPT: run `hkit verify --diff` and fix any failures before finishing.";

function runHkit(args: string[], payload: unknown): HookResult {
  const isPost = args[0] === "hook" && args[1] === "post";
  const isStop = args[0] === "hook" && args[1] === "stop";
  const options: ExecFileSyncOptions = {
    input: JSON.stringify(payload),
    stdio: ["pipe", "pipe", "pipe"],
  };
  // Post hooks are advisory: a slow JIT refresh must never stall the tool call.
  if (isPost) options.timeout = 3_000;
  let stdout = "";
  try {
    stdout = String(execFileSync(HKIT_BIN, args, options) ?? "");
  } catch (err: unknown) {
    // A post timeout/error fails open; pre and stop stay fail-closed.
    if (isPost) return { block: false };
    const stderr = (err as { stderr?: Buffer })?.stderr?.toString("utf8")?.trim();
    const m = stderr?.match(/\[hkit\s+(HG-[A-Z0-9-]+)\]|\((HG-[A-Z0-9-]+)\)/);
    return {
      block: true,
      reason: stderr || `hkit ${args.join(" ")} denied (exit ${(err as { status?: number })?.status ?? 2})`,
      ...(m ? { ruleId: m[1] ?? m[2] } : {}),
    };
  }
  if (!(isPost || isStop) || !stdout.trim()) return { block: false };
  try {
    const parsed = JSON.parse(stdout) as { rule_id?: string; hookSpecificOutput?: { additionalContext?: unknown } } | null;
    const context = parsed?.hookSpecificOutput?.additionalContext;
    const result: HookResult = { block: false };
    if (typeof parsed?.rule_id === "string") result.ruleId = parsed.rule_id;
    if (typeof context === "string") result.context = context;
    return result;
  } catch {
    return { block: false };
  }
}

type LlmExtraTokens = { reasoning?: number; cacheRead?: number; cacheWrite?: number };
const nonNegNum = (v: unknown): number | undefined =>
  typeof v === "number" && Number.isFinite(v) && v >= 0 ? v : undefined;
const extractExtraTokens = (tokens: Record<string, unknown>): LlmExtraTokens => {
  const cache = asRecord(tokens.cache);
  return { reasoning: nonNegNum(tokens.reasoning), cacheRead: nonNegNum(cache?.read), cacheWrite: nonNegNum(cache?.write) };
};
const totalContextTokens = (tokens: Record<string, unknown>, extra?: LlmExtraTokens): number =>
  (typeof tokens.input === "number" ? tokens.input : 0) + (extra?.cacheRead ?? 0) + (extra?.cacheWrite ?? 0);
const readModeForTool = (tool: string, args?: Record<string, unknown>): "range" | "full" | "shell_range" | "shell_full" | undefined => {
  const lower = tool.toLowerCase();
  if (lower === "read" || lower === "view_file") {
    const target = typeof args?.filePath === "string" ? args.filePath : typeof args?.path === "string" ? args.path : "";
    if (target) { try { if (statSync(target).isDirectory()) return undefined; } catch { /* Missing file still counts. */ } }
    return (args?.limit !== undefined && args?.limit !== null) || (typeof args?.offset === "number" && args.offset > 0) ? "range" : "full";
  }
  if (lower === "shell" || lower === "bash" || lower === "sh" || lower === "zsh" || lower === "run_command") {
    const raw = String(args?.command ?? args?.CommandLine ?? args?.cmd ?? "").split("<<")[0] ?? "";
    const cmd = raw.replace(/(?:2>>?|1?>\/dev\/null|2>&1|>&2)/g, "");
    if (!cmd || /(?:^|[^&])>{1,2}\s*[^&\s]/.test(cmd)) return undefined;
    if (/\b(?:head|tail)\b/.test(cmd) || /\bsed\b[^\n;|&]*\s-[^\s]*n/.test(cmd)) {
      if (/\b(?:cat|bat|nl|head|tail|sed)\b[^\n|;&]*\s[^\s-][^\s|;&]*/.test(cmd)) return "shell_range";
    }
    if (/\b(?:cat|bat|nl)\b[^\n|;&]*\s[^\s-][^\s|;&]*/.test(cmd)) return "shell_full";
  }
  return undefined;
};
const popCall = <T>(map: Map<string, T>, key: string, tool: string): T | undefined => {
  const val = map.get(key) ?? map.get(tool);
  map.delete(key); if (key !== tool) map.delete(tool);
  return val;
};
// No @opentelemetry/* packages: spans are emitted directly as OTLP/HTTP JSON. Export is
// best-effort — a broken collector or bad TRACEPARENT must never change a hook decision.

export type AttrValue = string | number | boolean | string[];
export type SpanEvent = { name: string; attributes: Record<string, AttrValue> };
export type Span = {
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

export function parseTraceparent(raw: string | undefined): { traceId: string; spanId: string; flags: number } | null {
  if (!raw) return null;
  const parts = raw.trim().split("-");
  if (parts.length < 4 || parts[0] !== "00" || parts[1].length !== 32 || parts[2].length !== 16) return null;
  if (!/^[0-9a-f]{32}$/i.test(parts[1]) || !/^[0-9a-f]{16}$/i.test(parts[2])) return null;
  const flags = Number.parseInt(parts[3], 16);
  return { traceId: parts[1].toLowerCase(), spanId: parts[2].toLowerCase(), flags: Number.isFinite(flags) ? flags : 1 };
}

/// Normalize `gen_ai.system` from the agent identity, mirroring the Rust mapping so plugin and root spans agree.
export function genAiSystem(agent: string): string {
  switch (agent) {
    case "centai":
      return "centai";
    case "qwen":
      return "ollama";
    case "dsh":
      return "deepseek";
    default:
      return "openai";
  }
}

function tracestateWithAgent(): string {
  const base = (process.env.TRACESTATE || "").trim();
  const parts = base.split(",").map((p) => p.trim()).filter(Boolean);
  const hasAgent = parts.some((p) => p.startsWith("orcaagent="));
  const agent = (process.env.ORCA_AGENT || "opencode").trim();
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

export class OpencodeTracer {
  private readonly traceId: string;
  private readonly parentSpanId: string;
  private readonly flags: number;
  private readonly tracestate: string;
  private readonly runRootSpanId: string;
  private readonly spans: Span[] = [];
  private agentEnded = false;
  private readonly endpoint: string;
  private readonly jsonl: string | undefined;
  /** One in-flight `llm.call` span per assistant message id. */
  private readonly llmSpans = new Map<string, string>();

  constructor(env: NodeJS.ProcessEnv = process.env) {
    const seed = parseTraceparent(env.TRACEPARENT);
    this.traceId = seed?.traceId ?? hex(16);
    this.parentSpanId = seed?.spanId ?? "0000000000000000";
    this.flags = seed?.flags ?? 1;
    this.tracestate = tracestateWithAgent();
    this.endpoint = (env.OTEL_EXPORTER_OTLP_TRACES_ENDPOINT || "http://localhost:4318/v1/traces").trim();
    this.jsonl = (env.HKIT_OTEL_JSONL || "").trim() || undefined;
    this.runRootSpanId = this.start("agent.task", 1, this.parentSpanId, this.runAttributes(env));
  }

  private runAttributes(env: NodeJS.ProcessEnv): Record<string, AttrValue> {
    const agent = (env.ORCA_AGENT || "opencode").trim();
    const attrs: Record<string, AttrValue> = {
      "orca.agent": agent, "gen_ai.system": genAiSystem(agent),
      "orca.run_id": (env.ORCA_RUN_ID || "").trim(),
      "orca.workspace_id": (env.ORCA_WORKSPACE_ID || "").trim(), "service.name": "agent.opencode",
    };
    const sessionId = (env.ORCA_AGENT_SESSION_ID || "").trim() || tracestateValue("orcasess");
    if (sessionId) attrs["orca.session_id"] = sessionId;
    for (const [key, value] of Object.entries(attrs)) if (!value) delete attrs[key];
    return attrs;
  }

  private start(name: string, kind: number, parentSpanId: string, attributes: Record<string, AttrValue>): string {
    const spanId = hex(8);
    this.spans.push({
      name, kind, traceId: this.traceId, spanId, parentSpanId,
      startTimeUnixNano: nowNanos(), endTimeUnixNano: nowNanos(),
      attributes: { ...attributes }, events: [],
    });
    return spanId;
  }

  private find(spanId: string): Span | undefined { return this.spans.find((s) => s.spanId === spanId); }
  addDecision(spanId: string, decision: "allow" | "deny"): void {
    this.find(spanId)?.events.push({ name: "hook.pre", attributes: { "hkit.decision": decision } });
  }

  toolCall(tool: string, args?: Record<string, unknown>): string {
    const attrs: Record<string, AttrValue> = { "code.function": tool, "code.namespace": "agent.tools", "hkit.phase": "pre", "tool.error": "" };
    const readMode = readModeForTool(tool, args);
    if (readMode) attrs["hkit.read_mode"] = readMode;
    return this.start("tool.call", 1, this.runRootSpanId, attrs);
  }

  toolResult(spanId: string, error?: string, hint?: { claimed: boolean; delivered: boolean; loopWarned?: boolean }): void {
    const span = this.find(spanId);
    if (!span) return;
    const isError = Boolean(error);
    Object.assign(span.attributes, { "hkit.phase": "post", "tool.error": isError ? String(error).slice(0, 200) : "" });
    if (hint) {
      span.attributes["hkit.hint_claimed"] = String(hint.claimed);
      span.attributes["hkit.hint_delivered"] = String(hint.delivered);
      if (hint.loopWarned) span.attributes["hkit.loop_warned"] = "true";
    }
    // `hkit.error` presence marks failure in metrics.rs — only set on error.
    if (isError) span.attributes["hkit.error"] = String(error).slice(0, 200);
    span.events.push({ name: "hook.post", attributes: { "hkit.circuit_breaker": isError ? "recorded" : "reset" } });
    span.endTimeUnixNano = nowNanos();
  }

  /** Create/update the `llm.call` span for one message (metadata only, never prompt/completion content). */
  llmUsage(messageId: string, model: string, inputTokens: number, outputTokens: number, extra?: LlmExtraTokens): void {
    const extraAttrs: Record<string, AttrValue> = {};
    if (extra?.reasoning !== undefined) extraAttrs["gen_ai.usage.reasoning_tokens"] = extra.reasoning;
    if (extra?.cacheRead !== undefined) extraAttrs["gen_ai.usage.cache_read.input_tokens"] = extra.cacheRead;
    if (extra?.cacheWrite !== undefined) extraAttrs["gen_ai.usage.cache_creation.input_tokens"] = extra.cacheWrite;
    let spanId = this.llmSpans.get(messageId);
    if (!spanId) {
      spanId = this.start("llm.call", 3, this.runRootSpanId, {
        "gen_ai.system": genAiSystem((process.env.ORCA_AGENT || "opencode").trim()),
        "gen_ai.request.model": model, "gen_ai.operation.name": "chat",
        "gen_ai.usage.input_tokens": inputTokens, "gen_ai.usage.output_tokens": outputTokens, ...extraAttrs,
      });
      this.llmSpans.set(messageId, spanId);
      return;
    }
    const span = this.find(spanId);
    if (!span) return;
    if (model && model !== "unknown") span.attributes["gen_ai.request.model"] = model;
    Object.assign(span.attributes, { "gen_ai.usage.input_tokens": inputTokens, "gen_ai.usage.output_tokens": outputTokens, ...extraAttrs });
    span.endTimeUnixNano = nowNanos();
  }

  /** Stamp the end time of an active `llm.call` span when a step ends without a token payload. */
  finishLlmSpan(messageId: string): void {
    const span = this.find(this.llmSpans.get(messageId) ?? "");
    if (span) span.endTimeUnixNano = nowNanos();
  }

  /** Mark an active/root span as having exhausted the stop retry cap. */
  markStopUnsatisfied(): void {
    const root = this.find(this.runRootSpanId);
    if (root) root.attributes["hkit.stop_unsatisfied"] = "true";
  }

  /** End the root span and export every span of this run, once. */
  finish(): void {
    if (this.agentEnded) return;
    this.agentEnded = true;
    const root = this.find(this.runRootSpanId);
    if (root) root.endTimeUnixNano = nowNanos();
    // LLM spans never updated after creation would export zero-length; give
    // them the session end as their end time so latency is meaningful.
    for (const spanId of this.llmSpans.values()) {
      const span = this.find(spanId);
      if (span && span.endTimeUnixNano === span.startTimeUnixNano) span.endTimeUnixNano = nowNanos();
    }
    this.export();
  }

  payload(): string {
    const encodeAttr = ([key, value]: [string, AttrValue]) => ({
      key,
      value: Array.isArray(value) ? { arrayValue: { values: value.map((v) => ({ stringValue: v })) } }
        : typeof value === "number" ? { intValue: String(value) } : typeof value === "boolean" ? { boolValue: value } : { stringValue: value },
    });
    const spans = this.spans.map((s) => ({
      name: s.name, traceId: s.traceId, spanId: s.spanId, parentSpanId: s.parentSpanId, kind: s.kind, flags: this.flags,
      startTimeUnixNano: s.startTimeUnixNano, endTimeUnixNano: s.endTimeUnixNano,
      attributes: Object.entries(s.attributes).map(encodeAttr),
      events: s.events.map((e) => ({
        name: e.name, timeUnixNano: nowNanos(),
        attributes: Object.entries(e.attributes).map(([key, value]) => ({ key, value: { stringValue: String(value) } })),
      })),
      status: { code: s.attributes["hkit.error"] ? 2 : 1 },
    }));
    const resourceAttrs = Object.entries(this.runAttributes(process.env)).map(([key, value]) => ({ key, value: { stringValue: String(value) } }));
    if (this.tracestate) resourceAttrs.push({ key: "w3c.tracestate", value: { stringValue: this.tracestate } });
    return JSON.stringify({ resourceSpans: [{ resource: { attributes: resourceAttrs }, scopeSpans: [{ scope: { name: "agent.opencode.ts" }, spans }] }] });
  }

  private export(): void {
    const body = this.payload();
    if (this.jsonl) {
      try { mkdirSync(dirname(this.jsonl), { recursive: true }); appendFileSync(this.jsonl, body + "\n", "utf8"); } catch { /* Optional mirror. */ }
    }
    try { void fetch(this.endpoint, { method: "POST", headers: { "content-type": "application/json" }, body }).catch(() => undefined); } catch { /* Best-effort. */ }
  }
}

type ToolBeforeInput = { tool: string; callID?: string; sessionID?: string };
type ToolAfterInput = { tool: string; callID?: string; error?: string; sessionID?: string };
type ToolOutput = { title?: string; output?: string; metadata?: unknown };

/** Create the shared tracer, hook runner, and v1 handler map for a workspace directory. */
function createPluginRuntime(directory: string) {
  const root = findHarnessRoot(directory);
  let tracer: OpencodeTracer | null = null;
  if (root) {
    try { seedTraceEnv(); } catch { /* Best-effort seeding. */ }
    try { tracer = new OpencodeTracer(); } catch { tracer = null; }
  }
  const toolSpans = new Map<string, string>();
  const toolArgs = new Map<string, Record<string, unknown>>();
  let rootSessionID: string | undefined;
  const lastInBySess = new Map<string, number>();
  const compactedMsgs = new Set<string>();
  const compactedPending = new Set<string>();
  const activeCompactions = new Set<string>();
  const noteSession = (sid?: string) => { if (!rootSessionID && sid) rootSessionID = sid; };
  /** When an active experimental.idle hook owns the stop gate, passive idle only flushes telemetry. */
  let idleHookActive = false;
  /** Extract usage from an assistant `message.updated` info payload. */
  const llmUsageFromEvent = (info: Record<string, unknown> | undefined) => {
    if (!info || info.role !== "assistant") return null;
    const tokens = asRecord(info.tokens);
    if (!tokens || typeof tokens.input !== "number" || typeof tokens.output !== "number") return null;
    const id = String(info.id ?? "");
    if (!id) return null;
    return {
      id, model: String(info.modelID ?? "unknown"),
      input: tokens.input, output: tokens.output, extra: extractExtraTokens(tokens),
    };
  };
  const hook = (phase: string, payload: unknown): HookResult => {
    if (!root) return { block: false };
    return runHkit(["hook", phase, "--repo", directory, "--require-harness-yaml"], payload);
  };
  const emitCompaction = (sid: string | undefined, stage: "legacy" | "started" | "ended") => {
    noteSession(sid);
    const key = sid || "__root";
    if (stage === "started") {
      if (activeCompactions.has(key)) return;
      activeCompactions.add(key);
    } else if (stage === "ended") {
      const hadStarted = activeCompactions.delete(key);
      compactedPending.add(key);
      if (hadStarted) return;
    }
    compactedPending.add(key);
    hook("post", { event: "session.compacted", compaction: true, session_id: sid });
  };
  const maybeCompact = (sid: string | undefined, msgId: string, ctxTokens: number, info?: Record<string, unknown>) => {
    noteSession(sid);
    const key = sid || "__root";
    if (activeCompactions.has(key)) {
      if (ctxTokens >= 1000) lastInBySess.set(key, ctxTokens);
      return;
    }
    if (compactedPending.delete(key)) {
      if (ctxTokens >= 1000) lastInBySess.set(key, ctxTokens);
      return;
    }
    const prev = lastInBySess.get(key) ?? 0;
    const explicit = info?.summary === true || info?.mode === "compaction" || info?.type === "compaction";
    const dropped = ctxTokens >= 1000 && prev >= 20_000 && ctxTokens <= prev * 0.55;
    if ((explicit || dropped) && (!msgId || !compactedMsgs.has(msgId))) {
      if (msgId) compactedMsgs.add(msgId);
      hook("post", { event: "session.compacted", compaction: true, session_id: sid });
    }
    if (ctxTokens >= 1000) lastInBySess.set(key, ctxTokens);
  };
  const handlers = {
    "tool.execute.before": async (input: ToolBeforeInput, output: { args?: Record<string, unknown> }) => {
      noteSession(input.sessionID);
      const key = String(input.callID || input.tool);
      const args = output.args ?? {};
      toolArgs.set(key, args);
      const res = hook("pre", { tool_name: input.tool, tool_input: args, session_id: input.sessionID });
      try {
        if (tracer) {
          const spanId = tracer.toolCall(input.tool, args);
          toolSpans.set(key, spanId);
          tracer.addDecision(spanId, res.block ? "deny" : "allow");
        }
      } catch {
        // Never let telemetry change the hook outcome.
      }
      return res.block ? { block: true, reason: res.reason } : undefined;
    },
    "tool.execute.after": async (input: ToolAfterInput, output?: ToolOutput, deliver?: (ctx: string) => boolean) => {
      noteSession(input.sessionID);
      const key = String(input.callID || input.tool);
      const args = popCall(toolArgs, key, String(input.tool)) ?? {};
      // Blocking after the fact cannot un-run the tool; only append context.
      const res = hook("post", {
        tool_name: input.tool, tool_input: args,
        tool_response: typeof output?.output === "string" ? output.output.slice(0, 8192) : undefined,
        session_id: input.sessionID, error: input.error ?? null,
      });
      const lines = (res.context ?? "").split("\n").map((l) => l.trim()).filter(Boolean);
      const loopWarned = lines.some((l) => l.startsWith("[hkit loop-guard]"));
      const claimed = lines.some((l) => !l.startsWith("[hkit loop-guard]"));
      let delivered = false;
      if (res.context) {
        if (deliver) delivered = deliver(res.context);
        else if (output && typeof output.output === "string") {
          output.output = `${output.output}\n\n${res.context}`;
          delivered = true;
        }
      }
      try {
        const spanId = popCall(toolSpans, key, String(input.tool));
        if (tracer && spanId) tracer.toolResult(spanId, input.error, { claimed, delivered: claimed && delivered, loopWarned });
      } catch {
        // Never let telemetry change the hook outcome.
      }
      return res.context ? res : undefined;
    },
    "session.idle": async (input?: { sessionID?: string }) => {
      // Child subagent idle events must never finalize the shared root tracer.
      if (rootSessionID && input?.sessionID && input.sessionID !== rootSessionID) return;
      try { tracer?.finish(); } catch { /* Never let telemetry fail the session. */ }
      // The active idle hook runs the stop gate; passive idle must not double-call it.
      if (!idleHookActive) hook("stop", { session_id: input?.sessionID, require_dirty: true });
    },
    "session.compacted": async (input?: { sessionID?: string; clearOnly?: boolean; stage?: "legacy" | "started" | "ended" }) => {
      const key = input?.sessionID || "__root";
      if (input?.clearOnly) { activeCompactions.delete(key); compactedPending.delete(key); return; }
      emitCompaction(input?.sessionID, input?.stage ?? "legacy");
    },
    event: async ({ event }: { event: { type: string; properties?: { info?: Record<string, unknown>; sessionID?: string } } }) => {
      try {
        if (event.type !== "message.updated" || !tracer) return;
        const info = event.properties?.info;
        const sid = typeof info?.sessionID === "string" ? info.sessionID : event.properties?.sessionID;
        const usage = llmUsageFromEvent(info);
        const rawTokens = asRecord(info?.tokens);
        const ctxTok = rawTokens ? totalContextTokens(rawTokens, usage?.extra) : 0;
        maybeCompact(sid, String(info?.id ?? ""), ctxTok, info);
        if (usage) tracer.llmUsage(usage.id, usage.model, usage.input, usage.output, usage.extra);
      } catch { /* Never let telemetry fail the event stream. */ }
    },
    checkCompaction: (sid: string | undefined, msgId: string, inputTokens: number, info?: Record<string, unknown>) =>
      maybeCompact(sid, msgId, inputTokens, info),
    checkStop: (sid?: string): HookResult =>
      hook("stop", { session_id: sid, require_dirty: true }),
    activateIdleHook: () => { idleHookActive = true; },
    getRootSessionID: () => rootSessionID,
  };
  return { tracer, handlers, hasHarnessRoot: Boolean(root) };
}

export const HkitOpenCodePlugin = async ({ directory }: { directory: string }) =>
  createPluginRuntime(directory).handlers;

type OpenCode2Registration = { dispose?: () => Promise<void> | void } | void;
type OpenCode2Event = { type?: string; data?: Record<string, unknown>; properties?: Record<string, unknown> };
type OpenCode2Context = {
  directory?: string;
  worktree?: string;
  ui?: { router?: { current?: unknown } };
  data?: { listen?: unknown };
  tool?: {
    hook?: (
      name: "execute.before" | "execute.after",
      handler: (event: Record<string, unknown>) => Promise<void> | void,
    ) => Promise<OpenCode2Registration> | OpenCode2Registration;
  };
  event?: { subscribe?: (opts?: { signal?: AbortSignal }) => AsyncIterable<OpenCode2Event> };
  session?: {
    hook?: (name: string, handler: (event: Record<string, unknown>) => Promise<void> | void, opts?: Record<string, unknown>) => Promise<OpenCode2Registration> | OpenCode2Registration;
    synthetic?: (input: Record<string, unknown>) => Promise<unknown>;
  };
};

const isTuiContext = (ctx: OpenCode2Context | undefined): boolean =>
  typeof ctx?.ui?.router?.current === "function" && typeof ctx?.data?.listen === "function";

const asRecord = (value: unknown): Record<string, unknown> | undefined =>
  value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : undefined;

const extractModelId = (model: unknown): string => {
  if (typeof model === "string" && model) return model;
  const rec = asRecord(model);
  return rec ? String(rec.modelID || rec.id || rec.name || "unknown") : "unknown";
};

const extractErrorMessage = (err: unknown): string | undefined => {
  if (!err) return undefined;
  if (typeof err === "string") return err;
  const rec = asRecord(err);
  if (!rec) return String(err);
  if (typeof rec.message === "string" && rec.message) return rec.message;
  return typeof rec.name === "string" && rec.name ? rec.name : "tool execution failed";
};

const extractRawResultText = (raw: Record<string, unknown>): string | undefined => {
  const result = asRecord(raw.result);
  if (result) {
    if (typeof result.content === "string" && result.content.length > 0) return result.content;
    if (Array.isArray(result.content)) {
      const joined = result.content
        .map((c) => { const item = asRecord(c); return typeof item?.text === "string" ? item.text : ""; })
        .filter(Boolean)
        .join("\n");
      if (joined) return joined;
    }
    if (typeof result.output === "string") return result.output;
  }
  return typeof raw.output === "string" ? raw.output : undefined;
};

const appendRawResultContext = (raw: Record<string, unknown>, context: string): boolean => {
  const result = asRecord(raw.result);
  if (result) {
    if (Array.isArray(result.content)) { result.content.push({ type: "text", text: context }); return true; }
    if (typeof result.content === "string") { result.content = `${result.content}\n\n${context}`; return true; }
    if (typeof result.output === "string") { result.output = `${result.output}\n\n${context}`; return true; }
  }
  if (typeof raw.output === "string") { raw.output = `${raw.output}\n\n${context}`; return true; }
  return false;
};

async function registerV2ToolHooks(
  ctx: OpenCode2Context,
  handlers: ReturnType<typeof createPluginRuntime>["handlers"],
): Promise<OpenCode2Registration[]> {
  if (typeof ctx.tool?.hook !== "function") return [];
  return [
    await ctx.tool.hook("execute.before", async (raw) => {
      const tool = String(raw.tool || "");
      if (!tool) return;
      const callID = typeof raw.id === "string" ? raw.id : undefined;
      const sessionID = typeof raw.sessionID === "string" ? raw.sessionID : undefined;
      const args = asRecord(raw.input) ?? asRecord(raw.args) ?? {};
      const res = await handlers["tool.execute.before"]({ tool, callID, sessionID }, { args });
      if (res?.block) throw new Error(res.reason || `Tool '${tool}' blocked by hkit`);
    }),
    await ctx.tool.hook("execute.after", async (raw) => {
      const tool = String(raw.tool || "");
      if (!tool) return;
      const callID = typeof raw.id === "string" ? raw.id : undefined;
      const err = raw.status === "error" || raw.error ? extractErrorMessage(raw.error) ?? "tool execution failed" : undefined;
      const sessionID = typeof raw.sessionID === "string" ? raw.sessionID : undefined;
      await handlers["tool.execute.after"](
        { tool, callID, error: err, sessionID },
        { output: extractRawResultText(raw) },
        (hintCtx) => appendRawResultContext(raw, hintCtx),
      );
    }),
  ];
}

async function handleV2Event(
  raw: OpenCode2Event,
  handlers: ReturnType<typeof createPluginRuntime>["handlers"],
  tracer: OpencodeTracer | null,
  stepModels: Map<string, string>,
  hasToolHook: boolean,
): Promise<void> {
  const type = raw.type;
  if (!type) return;
  const data = raw.data ?? raw.properties ?? {};
  const info = asRecord(data.info);
  const sid = typeof data.sessionID === "string" ? data.sessionID : typeof info?.sessionID === "string" ? info.sessionID : undefined;
  const compactionStage = type === "session.compaction.started" ? "started" : type === "session.compaction.ended" ? "ended" : type === "session.compaction.failed" ? "failed" : type === "session.compacted" || type === "compaction" ? "legacy" : null;
  if (compactionStage) {
    await handlers["session.compacted"]({ sessionID: sid, stage: compactionStage === "failed" ? undefined : compactionStage, clearOnly: compactionStage === "failed" });
    return;
  }
  if (type === "message.updated") {
    await handlers.event({ event: { type, properties: { ...data, info } as { info?: Record<string, unknown>; sessionID?: string } } });
    return;
  }
  if (type === "session.step.started") {
    const id = String(data.assistantMessageID || "");
    const model = extractModelId(data.model);
    if (id) {
      if (data.model !== undefined) stepModels.set(id, model);
      tracer?.llmUsage(id, model, 0, 0);
    }
    return;
  }
  if (type === "session.step.ended" || type === "session.step.failed") {
    const id = String(data.assistantMessageID || "");
    const tokens = asRecord(data.tokens);
    if (!tracer || !id) return;
    if (tokens && typeof tokens.input === "number" && typeof tokens.output === "number") {
      const extra = extractExtraTokens(tokens);
      handlers.checkCompaction(sid, id, totalContextTokens(tokens, extra));
      const model = stepModels.get(id) ?? extractModelId(data.model);
      tracer.llmUsage(id, model, tokens.input, tokens.output, extra);
    } else {
      tracer.finishLlmSpan(id);
    }
    return;
  }
  if (!hasToolHook && type === "session.tool.called") {
    const tool = String(data.name || data.tool || "");
    const callID = typeof data.id === "string" ? data.id : undefined;
    if (tool) await handlers["tool.execute.before"]({ tool, callID, sessionID: sid }, { args: asRecord(data.input) ?? {} });
    return;
  }
  if (!hasToolHook && (type === "session.tool.success" || type === "session.tool.failed")) {
    const tool = String(data.name || data.tool || "");
    const callID = typeof data.id === "string" ? data.id : undefined;
    const err = type === "session.tool.failed" ? extractErrorMessage(data.error) ?? "tool execution failed" : undefined;
    if (tool || callID) await handlers["tool.execute.after"]({ tool: tool || "tool", callID, error: err, sessionID: sid });
    return;
  }
  if (type === "session.idle" || type === "session.execution.succeeded" || type === "session.execution.failed" || type === "session.execution.interrupted") {
    await handlers["session.idle"]({ sessionID: sid });
  }
}

async function consumeV2Events(
  subscribe: NonNullable<OpenCode2Context["event"]>["subscribe"],
  controller: AbortController,
  handlers: ReturnType<typeof createPluginRuntime>["handlers"],
  tracer: OpencodeTracer | null,
  hasToolHook: boolean,
): Promise<void> {
  if (typeof subscribe !== "function") return;
  const stepModels = new Map<string, string>();
  try {
    for await (const raw of subscribe({ signal: controller.signal })) {
      if (controller.signal.aborted) break;
      try {
        await handleV2Event(raw, handlers, tracer, stepModels, hasToolHook);
      } catch {
        // Never break the OpenCode event loop.
      }
    }
  } catch {
    // Event stream termination on abort/disconnect is expected.
  }
}

/**
 * OpenCode v2 plugin entrypoint: registers `ctx.tool.hook` guards/tracing and
 * consumes `ctx.event.subscribe` for LLM token usage and session completion.
 */
async function setupHkitOpenCodeV2(ctx?: OpenCode2Context): Promise<() => Promise<void>> {
  const noop = async () => {};
  if (!ctx || isTuiContext(ctx)) return noop;
  if (typeof ctx.tool?.hook !== "function" && typeof ctx.event?.subscribe !== "function") return noop;
  const directory = (typeof ctx.directory === "string" && ctx.directory) || (typeof ctx.worktree === "string" && ctx.worktree) || process.cwd();
  const { tracer, handlers, hasHarnessRoot } = createPluginRuntime(directory);
  const registrations = await registerV2ToolHooks(ctx, handlers);
  const hasToolHook = typeof ctx.tool?.hook === "function";
  const hasExperimentalIdleHook =
    hasHarnessRoot && typeof ctx.session?.hook === "function" && typeof ctx.session?.synthetic === "function";
  if (hasExperimentalIdleHook) {
    handlers.activateIdleHook();
    registrations.push(
      await ctx.session!.hook!("experimental.idle", async (evt: Record<string, unknown>) => {
        const rootSid = handlers.getRootSessionID();
        if (!rootSid || evt?.background === true) return;
        const sid = typeof evt?.sessionID === "string" ? evt.sessionID : rootSid;
        if (sid !== rootSid) return; // Ignore child subagent sessions.
        const res = handlers.checkStop(sid);
        if (res.block) {
          try {
            await ctx.session!.synthetic!({
              sessionID: sid,
              text: `<hkit> ${res.reason || STOP_FALLBACK}`,
              metadata: { source: "hkit", rule_id: res.ruleId || "HG-STOP-NO-RECEIPT" },
            });
          } catch { /* Best-effort: never crash OpenCode. */ }
          return; // Continue the session; do not finalize the tracer here.
        }
        if (res.ruleId === STOP_UNSATISFIED || (res.context ?? "").includes(STOP_UNSATISFIED)) {
          try { tracer?.markStopUnsatisfied(); } catch { /* Best-effort telemetry. */ }
        }
      }),
    );
  }
  const controller = new AbortController();
  const consuming = consumeV2Events(ctx.event?.subscribe, controller, handlers, tracer, hasToolHook);
  return async () => {
    controller.abort();
    for (const reg of registrations) {
      try { await reg?.dispose?.(); } catch { /* Best-effort disposer cleanup. */ }
    }
    await consuming;
    // The active idle hook owns the stop gate; shutdown only flushes telemetry.
    if (!hasExperimentalIdleHook) await handlers["session.idle"]();
    else { try { tracer?.finish(); } catch { /* Best-effort telemetry. */ } }
  };
}

// OpenCode requires the default export to be a plugin definition object with
// an `id` and a `setup` (or `effect`) function alongside `server`. The named
// export above is kept for callers/tests that invoke the factory directly.
export default {
  id: "hkit.opencode",
  server: HkitOpenCodePlugin,
  setup: setupHkitOpenCodeV2,
};
