import { execFileSync, type ExecFileSyncOptions } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { randomBytes } from "node:crypto";
/** A directory carries a harness contract via `.harness/config.yaml` or legacy `harness.yaml`. */
function hasHarnessConfig(dir: string): boolean {
  return existsSync(join(dir, ".harness", "config.yaml")) || existsSync(join(dir, "harness.yaml"));
}
/** Walk parent dirs to the nearest harness contract, stopping at the git root. */
function findHarnessRoot(start: string): string | null {
  let dir = start;
  while (!hasHarnessConfig(dir) && !existsSync(join(dir, ".git"))) {
    const parent = dirname(dir);
    if (parent === dir) return null;
    dir = parent;
  }
  return hasHarnessConfig(dir) ? dir : null;
}
const HKIT_BIN = (process.env.HKIT_BIN || "hkit").trim();
const HKIT_LOAD_GUARD = "__hkitOpenCodeLoaded";
const HKIT_PLUGIN_VERSION = "s3";
/** Claim initialization for a resolved directory; a duplicate copy (stale repo-local vs user-level) is suppressed. */
function claimLoad(directory: string): boolean {
  const g = globalThis as typeof globalThis & { [HKIT_LOAD_GUARD]?: string };
  const key = `${resolve(directory)}@${HKIT_PLUGIN_VERSION}`;
  if (g[HKIT_LOAD_GUARD] === key) return false;
  g[HKIT_LOAD_GUARD] = key;
  return true;
}
/** Derive TRACEPARENT from ORCA_AGENT_SESSION_ID via `hkit run wrap`; best-effort. */
function seedTraceEnv(): void {
  const sid = (process.env.ORCA_AGENT_SESSION_ID || "").trim();
  if (!sid || (process.env.TRACEPARENT || "").trim()) return;
  let out: string;
  try { out = execFileSync(HKIT_BIN, ["run", "wrap", "--", "true"], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], timeout: 30_000 }); } catch { return; }
  const path = out.match(/(?:^|\s)output=(\S+)/)?.[1];
  if (!path) return;
  try {
    const meta = JSON.parse(readFileSync(join(path, "meta.json"), "utf8")) as Record<string, string>;
    if (!meta.traceparent || !meta.trace_id) return;
    process.env.TRACEPARENT = meta.traceparent;
    process.env.TRACESTATE = meta.tracestate || "";
    process.env.HKIT_OTEL_JSONL = join(path, "trace.otlp.json");
    process.env.ORCA_RUN_ID = meta.run_id || `wrap_${sid}`;
    process.env.ORCA_AGENT = meta.agent || "opencode";
    process.env.ORCA_WORKSPACE_ID = meta.worktree || ".";
  } catch { /* Fail open: session runs unseeded. */ }
}
type HookResult = { block: boolean; reason?: string; context?: string; ruleId?: string };
const STOP_UNSATISFIED = "HG-STOP-UNSATISFIED";
const STOP_FALLBACK = "HG-STOP-NO-RECEIPT: verification has not passed yet; fix any failing checks, then finish again.";
function runHkit(args: string[], payload: unknown): HookResult {
  const isPost = args[1] === "post", isStop = args[1] === "stop";
  const options: ExecFileSyncOptions = { input: JSON.stringify(payload), stdio: ["pipe", "pipe", "pipe"] };
  if (!isPost) options.env = { ...process.env, HKIT_AUTO_VERIFY: "1" };
  if (isPost) options.timeout = 3_000; // Post hooks are advisory: a slow JIT refresh must never stall a tool call.
  let stdout = "";
  try { stdout = String(execFileSync(HKIT_BIN, args, options) ?? ""); }
  catch (err: unknown) {
    if (isPost) return { block: false }; // Post timeout/error fails open; pre and stop stay fail-closed.
    const stderr = (err as { stderr?: Buffer })?.stderr?.toString("utf8")?.trim();
    const m = stderr?.match(/\[hkit\s+(HG-[A-Z0-9-]+)\]|\((HG-[A-Z0-9-]+)\)/);
    return { block: true, reason: stderr || `hkit ${args.join(" ")} denied (exit ${(err as { status?: number })?.status ?? 2})`, ...(m ? { ruleId: m[1] ?? m[2] } : {}) };
  }
  if (!(isPost || isStop) || !stdout.trim()) return { block: false };
  try {
    const parsed = JSON.parse(stdout) as { rule_id?: string; hookSpecificOutput?: { additionalContext?: unknown } } | null;
    const context = parsed?.hookSpecificOutput?.additionalContext;
    return { block: false, ...(typeof parsed?.rule_id === "string" ? { ruleId: parsed.rule_id } : {}), ...(typeof context === "string" ? { context } : {}) };
  } catch { return { block: false }; }
}
type LlmExtraTokens = { reasoning?: number; cacheRead?: number; cacheWrite?: number };
const nonNegNum = (v: unknown): number | undefined => typeof v === "number" && Number.isFinite(v) && v >= 0 ? v : undefined;
const extractExtraTokens = (t: Record<string, unknown>): LlmExtraTokens => {
  const cache = asRecord(t.cache);
  return { reasoning: nonNegNum(t.reasoning), cacheRead: nonNegNum(cache?.read), cacheWrite: nonNegNum(cache?.write) };
};
const totalContextTokens = (t: Record<string, unknown>, extra?: LlmExtraTokens): number =>
  (typeof t.input === "number" ? t.input : 0) + (extra?.cacheRead ?? 0) + (extra?.cacheWrite ?? 0);
const popCall = <T>(map: Map<string, T>, key: string, tool: string): T | undefined => {
  const val = map.get(key) ?? map.get(tool);
  map.delete(key); if (key !== tool) map.delete(tool);
  return val;
};
/** Forward the tool call id in both canonical and host-native field names for Rust normalization. */
const callIdFields = (callID?: string): Record<string, string> => callID ? { tool_use_id: callID, callID } : {};
export type AttrValue = string | number | boolean | string[];
export type SpanEvent = { name: string; attributes: Record<string, AttrValue> };
export type Span = { name: string; kind: number; traceId: string; spanId: string; parentSpanId: string; startTimeUnixNano: string; endTimeUnixNano: string; attributes: Record<string, AttrValue>; events: SpanEvent[] };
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
    case "centai": return "centai";
    case "qwen": return "ollama";
    case "dsh": return "deepseek";
    default: return "openai";
  }
}
function tracestateWithAgent(): string {
  const parts = (process.env.TRACESTATE || "").trim().split(",").map((p) => p.trim()).filter(Boolean);
  const agent = (process.env.ORCA_AGENT || "opencode").trim();
  if (!parts.some((p) => p.startsWith("orcaagent=")) && agent) parts.push(`orcaagent=${agent}`);
  return parts.slice(0, 32).join(",");
}
function tracestateValue(key: string): string {
  for (const part of (process.env.TRACESTATE || "").trim().split(",")) {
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
  private readonly llmSpans = new Map<string, string>();
  private readonly llmFinalized = new Set<string>();
  private readonly dirty = new Set<string>();
  private readonly endpoint: string;
  private readonly jsonl: string | undefined;
  private agentEnded = false;
  private exportedSpanCount = 0;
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
      "orca.agent": agent, "gen_ai.system": genAiSystem(agent), "orca.run_id": (env.ORCA_RUN_ID || "").trim(),
      "orca.workspace_id": (env.ORCA_WORKSPACE_ID || "").trim(), "service.name": "agent.opencode",
    };
    const sessionId = (env.ORCA_AGENT_SESSION_ID || "").trim() || tracestateValue("orcasess");
    if (sessionId) attrs["orca.session_id"] = sessionId;
    for (const [key, value] of Object.entries(attrs)) if (!value) delete attrs[key];
    return attrs;
  }
  private markDirty(spanId: string): void { this.dirty.add(spanId); }
  private start(name: string, kind: number, parentSpanId: string, attributes: Record<string, AttrValue>): string {
    const spanId = hex(8), now = nowNanos();
    this.spans.push({ name, kind, traceId: this.traceId, spanId, parentSpanId, startTimeUnixNano: now, endTimeUnixNano: now, attributes: { ...attributes }, events: [] });
    this.markDirty(spanId);
    return spanId;
  }
  private find(spanId: string): Span | undefined { return this.spans.find((s) => s.spanId === spanId); }
  /** Reopen the run after an idle pause; the next `finish()` stamps a fresh root end time. */
  resume(): void {
    if (!this.agentEnded) return;
    this.agentEnded = false;
    const root = this.find(this.runRootSpanId);
    if (root) { root.endTimeUnixNano = root.startTimeUnixNano; this.markDirty(root.spanId); }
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
    this.llmFinalized.delete(spanId);
    this.markDirty(spanId);
  }
  /** Stamp the end time of an active `llm.call` span when a step ends without a token payload. */
  finishLlmSpan(messageId: string): void {
    const span = this.find(this.llmSpans.get(messageId) ?? "");
    if (span) { span.endTimeUnixNano = nowNanos(); this.llmFinalized.add(span.spanId); this.markDirty(span.spanId); }
  }
  /** Mark an active/root span as having exhausted the stop retry cap. */
  markStopUnsatisfied(): void {
    const root = this.find(this.runRootSpanId);
    if (root) { root.attributes["hkit.stop_unsatisfied"] = "true"; this.markDirty(root.spanId); }
  }
  /** End the root span and export spans added or updated since the previous finish. */
  finish(): void {
    if (this.agentEnded) return;
    this.agentEnded = true;
    const root = this.find(this.runRootSpanId);
    if (root) { root.endTimeUnixNano = nowNanos(); this.markDirty(root.spanId); }
    for (const spanId of this.llmSpans.values()) {
      if (this.llmFinalized.has(spanId)) continue; // already exported; never re-emit unchanged spans
      const span = this.find(spanId);
      if (span) { span.endTimeUnixNano = nowNanos(); this.llmFinalized.add(spanId); this.markDirty(spanId); }
    }
    this.export();
  }
  payload(include?: (span: Span) => boolean): string {
    const encodeAttr = ([key, value]: [string, AttrValue]) => ({
      key,
      value: Array.isArray(value) ? { arrayValue: { values: value.map((v) => ({ stringValue: v })) } }
        : typeof value === "number" ? { intValue: String(value) } : typeof value === "boolean" ? { boolValue: value } : { stringValue: value },
    });
    const spans = this.spans.filter((s) => !include || include(s)).map((s) => ({
      name: s.name, traceId: s.traceId, spanId: s.spanId, parentSpanId: s.parentSpanId, kind: s.kind, flags: this.flags,
      startTimeUnixNano: s.startTimeUnixNano, endTimeUnixNano: s.endTimeUnixNano,
      attributes: Object.entries(s.attributes).map(encodeAttr),
      events: s.events.map((e) => ({ name: e.name, timeUnixNano: nowNanos(), attributes: Object.entries(e.attributes).map(([key, value]) => ({ key, value: { stringValue: String(value) } })) })),
      status: { code: s.attributes["hkit.error"] ? 2 : 1 },
    }));
    const resourceAttrs = Object.entries(this.runAttributes(process.env)).map(([key, value]) => ({ key, value: { stringValue: String(value) } }));
    if (this.tracestate) resourceAttrs.push({ key: "w3c.tracestate", value: { stringValue: this.tracestate } });
    return JSON.stringify({ resourceSpans: [{ resource: { attributes: resourceAttrs }, scopeSpans: [{ scope: { name: "agent.opencode.ts" }, spans }] }] });
  }
  private export(): void {
    const changed = new Set(this.dirty);
    for (let i = this.exportedSpanCount; i < this.spans.length; i++) changed.add(this.spans[i]!.spanId);
    if (!changed.size) return;
    const body = this.payload((s) => changed.has(s.spanId));
    if (this.jsonl) {
      try { mkdirSync(dirname(this.jsonl), { recursive: true }); appendFileSync(this.jsonl, body + "\n", "utf8"); } catch { /* Optional mirror. */ }
    }
    try { void fetch(this.endpoint, { method: "POST", headers: { "content-type": "application/json" }, body }).catch(() => undefined); } catch { /* Best-effort. */ }
    this.exportedSpanCount = this.spans.length;
    this.dirty.clear();
  }
}
type ToolBeforeInput = { tool: string; callID?: string; sessionID?: string };
type ToolAfterInput = { tool: string; callID?: string; error?: string; sessionID?: string };
type ToolOutput = { title?: string; output?: string; metadata?: unknown };
type CapsuleEntry = {
  put?: (input: { sessionID: string; key: string; value: unknown }) => Promise<unknown>;
  remove?: (input: { sessionID: string; key: string }) => Promise<unknown>;
};
type CapsuleSession = {
  instructions?: { entry?: CapsuleEntry };
  synthetic?: (input: Record<string, unknown>) => Promise<unknown>;
};
const CAPSULE_KEY = "hkit-capsule";
const CAPSULE_META = { source: "hkit", rule_id: "HG-POST-COMPACT" };
/** Own compaction-cycle state and deliver the capsule with at most one hook per cycle. */
function createCompactionCapsule(deps: {
  hook: (phase: string, payload: unknown) => HookResult;
  noteSession: (sid?: string) => void;
  rootSid: () => string | undefined;
  session: () => CapsuleSession | undefined;
  lastInBySess: Map<string, number>;
}) {
  const active = new Set<string>(), pending = new Set<string>(), msgs = new Set<string>(), inCycle = new Set<string>();
  const prewarmed = new Map<string, Promise<unknown>>(), buffered = new Map<string, string>(), lastAt = new Map<string, number>();
  const keyOf = (sid?: string) => sid || "__root";
  const target = (sid?: string) => sid || deps.rootSid();
  const post = (sid?: string) => deps.hook("post", { event: "session.compacted", compaction: true, session_id: sid });
  const cool = (key: string) => Date.now() - (lastAt.get(key) ?? 0) < 5_000;

  const deliver = async (sid: string | undefined, text: string | undefined, meta: boolean) => {
    const tid = target(sid);
    if (!tid || !text?.trim()) return;
    const entry = deps.session()?.instructions?.entry;
    if (typeof entry?.put === "function") {
      try { await entry.put({ sessionID: tid, key: CAPSULE_KEY, value: text }); } catch { /* Best-effort. */ }
    } else {
      try { await deps.session()?.synthetic?.({ sessionID: tid, text, delivery: "steer", resume: false, ...(meta ? { metadata: CAPSULE_META } : {}) }); } catch { /* Best-effort. */ }
    }
  };

  const prewarm = (key: string, sid: string | undefined, res: HookResult) => {
    const tid = target(sid);
    if (!res.context?.trim() || !tid) return;
    const entry = deps.session()?.instructions?.entry;
    if (typeof entry?.put !== "function") { buffered.set(key, res.context); return; }
    prewarmed.set(key, (async () => {
      try { await entry.remove?.({ sessionID: tid, key: CAPSULE_KEY }); } catch { /* Best-effort. */ }
      try { await entry.put({ sessionID: tid, key: CAPSULE_KEY, value: res.context }); } catch { /* Best-effort. */ }
    })());
  };

  const fallback = async (sid?: string) => {
    const res = post(sid);
    lastAt.set(keyOf(sid), Date.now());
    await deliver(sid, res.context, false);
  };

  const emit = async (sid: string | undefined, stage: "legacy" | "started" | "ended") => {
    deps.noteSession(sid);
    const key = keyOf(sid);
    if (stage === "started") {
      if (active.has(key)) return;
      active.add(key); inCycle.add(key);
      prewarm(key, sid, post(sid));
      return;
    }
    if (stage === "ended") {
      active.delete(key); pending.add(key);
      if (!inCycle.delete(key)) { await fallback(sid); return; }
      const p = prewarmed.get(key);
      if (p) { prewarmed.delete(key); await p.catch(() => {}); return; }
      const text = buffered.get(key);
      buffered.delete(key);
      if (text) await deliver(sid, text, true);
      return;
    }
    if (!active.has(key) && !cool(key)) await fallback(sid);
  };

  const clear = async (sid?: string) => {
    const key = keyOf(sid);
    active.delete(key); pending.delete(key); inCycle.delete(key); buffered.delete(key);
    const p = prewarmed.get(key);
    if (p) { prewarmed.delete(key); await p.catch(() => {}); }
    const tid = target(sid);
    if (!tid) return;
    try { await deps.session()?.instructions?.entry?.remove?.({ sessionID: tid, key: CAPSULE_KEY }); } catch { /* Best-effort. */ }
  };

  const maybeCompact = (sid: string | undefined, msgId: string, ctxTokens: number, info?: Record<string, unknown>) => {
    deps.noteSession(sid);
    const key = keyOf(sid);
    if (active.has(key) || pending.delete(key) || cool(key)) {
      if (ctxTokens >= 1000) deps.lastInBySess.set(key, ctxTokens);
      return;
    }
    const prev = deps.lastInBySess.get(key) ?? 0;
    const explicit = info?.summary === true || info?.mode === "compaction" || info?.type === "compaction";
    const dropped = ctxTokens >= 1000 && prev >= 20_000 && ctxTokens <= prev * 0.55;
    if ((explicit || dropped) && (!msgId || !msgs.has(msgId))) {
      if (msgId) msgs.add(msgId);
      void fallback(sid);
    }
    if (ctxTokens >= 1000) deps.lastInBySess.set(key, ctxTokens);
  };

  return { emit, clear, maybeCompact };
}
/** Create the shared tracer, hook runner, and v1 handler map for a workspace directory. */

function createPluginRuntime(directory: string, ctxSession?: CapsuleSession) {
  const root = findHarnessRoot(directory);
  let tracer: OpencodeTracer | null = null;
  if (root) {
    try { seedTraceEnv(); } catch { /* Best-effort seeding. */ }
    try { tracer = new OpencodeTracer(); } catch { tracer = null; }
  }
  const toolArgs = new Map<string, Record<string, unknown>>();
  let rootSessionID: string | undefined;
  const lastInBySess = new Map<string, number>();
  const lastModelBySess = new Map<string, string>();
  const lastWindowBySess = new Map<string, number>();
  const noteSession = (sid?: string) => { if (!rootSessionID && sid) rootSessionID = sid; };
  /** When an active experimental.idle hook owns the stop gate, passive idle only flushes telemetry. */
  let idleHookActive = false;
  const llmUsageFromEvent = (info: Record<string, unknown> | undefined) => {
    if (!info || info.role !== "assistant") return null;
    const tokens = asRecord(info.tokens);
    if (!tokens || typeof tokens.input !== "number" || typeof tokens.output !== "number") return null;
    const id = String(info.id ?? "");
    return id ? { id, model: String(info.modelID ?? "unknown"), input: tokens.input, output: tokens.output, extra: extractExtraTokens(tokens) } : null;
  };
  const hook = (phase: string, payload: unknown): HookResult =>
    root ? runHkit(["hook", phase, "--host", "opencode", "--repo", directory, "--require-harness-yaml"], payload) : { block: false };
  const capsule = createCompactionCapsule({
    hook, noteSession, lastInBySess,
    rootSid: () => rootSessionID,
    session: () => ctxSession,
  });
  /** Remember the session's current model; a model switch drops any stale window. */
  const noteModel = (sid: string | undefined, model: string) => {
    const key = sid || "__root";
    if (lastModelBySess.get(key) === model) return; // Same model keeps its window.
    lastModelBySess.set(key, model);
    lastWindowBySess.delete(key);
  };
  /** Remember a window only while it still belongs to the session's current model. */
  const noteWindow = (sid: string | undefined, model: string, window: number) => {
    const key = sid || "__root";
    if (lastModelBySess.get(key) !== model) return;
    lastWindowBySess.set(key, window);
  };
  const handlers = {
    "tool.execute.before": async (input: ToolBeforeInput, output: { args?: Record<string, unknown> }) => {
      noteSession(input.sessionID);
      tracer?.resume();
      const args = output.args ?? {};
      toolArgs.set(String(input.callID || input.tool), args);
      const res = hook("pre", { tool_name: input.tool, ...callIdFields(input.callID), tool_input: args, session_id: input.sessionID });
      return res.block ? { block: true, reason: res.reason } : undefined;
    },
    "tool.execute.after": async (input: ToolAfterInput, output?: ToolOutput, deliver?: (ctx: string) => boolean) => {
      noteSession(input.sessionID);
      const args = popCall(toolArgs, String(input.callID || input.tool), String(input.tool)) ?? {};
      const key = input.sessionID || "__root";
      const model = lastModelBySess.get(key), window = lastWindowBySess.get(key);
      const res = hook("post", {
        tool_name: input.tool, ...callIdFields(input.callID), tool_input: args,
        tool_response: typeof output?.output === "string" ? output.output.slice(0, 8192) : undefined,
        session_id: input.sessionID, error: input.error ?? null, cwd: process.cwd(),
        context_tokens: lastInBySess.get(key),
        ...(model ? { context_model: model } : {}),
        ...(window ? { context_window: window } : {}),
      });
      if (res.context) {
        if (deliver) deliver(res.context);
        else if (output && typeof output.output === "string") output.output = `${output.output}\n\n${res.context}`;
      }
      return res.context ? res : undefined;
    },
    "session.idle": async (input?: { sessionID?: string }) => {
      if (rootSessionID && input?.sessionID && input.sessionID !== rootSessionID) return;
      try { tracer?.finish(); } catch { /* Never let telemetry fail the session. */ }
      if (!idleHookActive) hook("stop", { session_id: input?.sessionID, require_dirty: true });
    },
    "session.compacted": async (input?: { sessionID?: string; clearOnly?: boolean; stage?: "legacy" | "started" | "ended" }) => {
      if (input?.clearOnly) { await capsule.clear(input.sessionID); return; }
      await capsule.emit(input?.sessionID, input?.stage ?? "legacy");
    },
    event: async ({ event }: { event: { type: string; properties?: { info?: Record<string, unknown>; sessionID?: string } } }) => {
      try {
        if (event.type !== "message.updated") return;
        tracer?.resume();
        const info = event.properties?.info;
        const sid = typeof info?.sessionID === "string" ? info.sessionID : event.properties?.sessionID;
        const usage = llmUsageFromEvent(info);
        const rawTokens = asRecord(info?.tokens);
        const ctxTok = rawTokens ? totalContextTokens(rawTokens, usage?.extra ?? extractExtraTokens(rawTokens)) : 0;
        capsule.maybeCompact(sid, String(info?.id ?? ""), ctxTok, info);
        if (usage && tracer) tracer.llmUsage(usage.id, usage.model, usage.input, usage.output, usage.extra);
      } catch { /* Never let telemetry fail the event stream. */ }
    },
    checkCompaction: (sid: string | undefined, msgId: string, inputTokens: number, info?: Record<string, unknown>) => capsule.maybeCompact(sid, msgId, inputTokens, info),
    checkStop: (sid?: string): HookResult => hook("stop", { session_id: sid, require_dirty: true }),
    activateIdleHook: () => { idleHookActive = true; },
    getRootSessionID: () => rootSessionID,
  };
  return { tracer, handlers, noteModel, noteWindow, hasHarnessRoot: Boolean(root) };
}
/** Inert handlers returned for a suppressed duplicate plugin load (no hooks, no telemetry). */
function inertHandlers(): ReturnType<typeof createPluginRuntime>["handlers"] {
  const noop = async () => undefined;
  return {
    "tool.execute.before": noop, "tool.execute.after": noop, "session.idle": noop, "session.compacted": noop,
    event: noop, checkCompaction: noop, checkStop: () => ({ block: false }), activateIdleHook: noop,
    getRootSessionID: () => undefined,
  };
}

export const HkitOpenCodePlugin = async ({ directory }: { directory: string }) =>
  claimLoad(directory) ? createPluginRuntime(directory).handlers : inertHandlers();

type OpenCode2Registration = { dispose?: () => Promise<void> | void } | void;
type OpenCode2Event = { type?: string; data?: Record<string, unknown>; properties?: Record<string, unknown> };
type OpenCode2Context = {
  directory?: string; worktree?: string;
  ui?: { router?: { current?: unknown } }; data?: { listen?: unknown };
  tool?: {
    hook?: (name: "execute.before" | "execute.after", handler: (event: Record<string, unknown>) => Promise<void> | void) => Promise<OpenCode2Registration> | OpenCode2Registration;
  };
  event?: { subscribe?: (opts?: { signal?: AbortSignal }) => AsyncIterable<OpenCode2Event> };
  model?: { list?: (input?: Record<string, unknown>) => Promise<unknown> };
  session?: {
    hook?: (name: string, handler: (event: Record<string, unknown>) => Promise<void> | void, opts?: Record<string, unknown>) => Promise<OpenCode2Registration> | OpenCode2Registration;
    synthetic?: (input: Record<string, unknown>) => Promise<unknown>;
    instructions?: { entry?: CapsuleEntry };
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
  return typeof rec.message === "string" && rec.message ? rec.message : typeof rec.name === "string" && rec.name ? rec.name : "tool execution failed";
};
const extractRawResultText = (raw: Record<string, unknown>): string | undefined => {
  const result = asRecord(raw.result);
  if (result) {
    if (typeof result.content === "string" && result.content.length > 0) return result.content;
    if (Array.isArray(result.content)) {
      const joined = result.content.map((c) => { const item = asRecord(c); return typeof item?.text === "string" ? item.text : ""; }).filter(Boolean).join("\n");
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
  // SPEC-H49 T02: handle failed tool calls with raw.error
  const err = raw.error;
  if (typeof err === "string" && err) { raw.error = `${err}\n\n${context}`; return true; }
  const errRec = asRecord(err);
  if (errRec && typeof errRec.message === "string" && errRec.message) { errRec.message = `${errRec.message}\n\n${context}`; return true; }
  return false;
};

async function registerV2ToolHooks(ctx: OpenCode2Context, handlers: ReturnType<typeof createPluginRuntime>["handlers"]): Promise<OpenCode2Registration[]> {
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

type V2ModelHooks = {
  noteModel: (sid: string | undefined, model: string) => void;
  noteWindow: (sid: string | undefined, model: string, window: number) => void;
  lookupWindow: (providerID: string, id: string) => Promise<number | undefined>;
};

async function handleV2Event(raw: OpenCode2Event, handlers: ReturnType<typeof createPluginRuntime>["handlers"], tracer: OpencodeTracer | null, stepModels: Map<string, string>, hasToolHook: boolean, models: V2ModelHooks): Promise<void> {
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
    const id = String(data.assistantMessageID || ""), model = extractModelId(data.model);
    const ref = asRecord(data.model);
    const providerID = typeof ref?.providerID === "string" ? ref.providerID : "";
    const modelID = typeof ref?.id === "string" ? ref.id : "";
    if (providerID && modelID) {
      const full = `${providerID}/${modelID}`;
      models.noteModel(sid, full); // Synchronously, before the window lookup can await.
      try {
        const window = await models.lookupWindow(providerID, modelID);
        if (window !== undefined) models.noteWindow(sid, full, window);
      } catch { /* Window lookup never throws into OpenCode. */ }
    }
    if (id) {
      if (data.model !== undefined) stepModels.set(id, model);
      tracer?.resume();
      tracer?.llmUsage(id, model, 0, 0);
    }
    return;
  }
  if (type === "session.step.ended" || type === "session.step.failed") {
    const id = String(data.assistantMessageID || ""), tokens = asRecord(data.tokens);
    if (!tracer || !id) return;
    if (tokens && typeof tokens.input === "number" && typeof tokens.output === "number") {
      const extra = extractExtraTokens(tokens);
      handlers.checkCompaction(sid, id, totalContextTokens(tokens, extra));
      tracer.llmUsage(id, stepModels.get(id) ?? extractModelId(data.model), tokens.input, tokens.output, extra);
    } else tracer.finishLlmSpan(id);
    return;
  }
  if (!hasToolHook && type === "session.tool.called") {
    const tool = String(data.name || data.tool || ""), callID = typeof data.id === "string" ? data.id : undefined;
    if (tool) await handlers["tool.execute.before"]({ tool, callID, sessionID: sid }, { args: asRecord(data.input) ?? {} });
    return;
  }
  if (!hasToolHook && (type === "session.tool.success" || type === "session.tool.failed")) {
    const tool = String(data.name || data.tool || ""), callID = typeof data.id === "string" ? data.id : undefined;
    const err = type === "session.tool.failed" ? extractErrorMessage(data.error) ?? "tool execution failed" : undefined;
    if (tool || callID) await handlers["tool.execute.after"]({ tool: tool || "tool", callID, error: err, sessionID: sid });
    return;
  }
  if (type === "session.idle" || type === "session.execution.succeeded" || type === "session.execution.failed" || type === "session.execution.interrupted") {
    await handlers["session.idle"]({ sessionID: sid });
  }
}

async function consumeV2Events(subscribe: NonNullable<OpenCode2Context["event"]>["subscribe"], controller: AbortController, handlers: ReturnType<typeof createPluginRuntime>["handlers"], tracer: OpencodeTracer | null, hasToolHook: boolean, models: V2ModelHooks): Promise<void> {
  if (typeof subscribe !== "function") return;
  const stepModels = new Map<string, string>();
  try {
    for await (const raw of subscribe({ signal: controller.signal })) {
      if (controller.signal.aborted) break;
      try { await handleV2Event(raw, handlers, tracer, stepModels, hasToolHook, models); } catch { /* Never break the OpenCode event loop. */ }
    }
  } catch { /* Event stream termination on abort/disconnect is expected. */ }
}
/** Cached `ctx.model.list()` window lookup: one caller-independent load per distinct ref. */
function createWindowLookup(ctx: OpenCode2Context): (providerID: string, id: string) => Promise<number | undefined> {
  let cache: Record<string, unknown>[] | null = null;
  let pending: Promise<Record<string, unknown>[]> | null = null;
  const attempted = new Set<string>();
  const load = (force = false): Promise<Record<string, unknown>[]> => {
    if (!force && cache) return Promise.resolve(cache);
    if (!force && pending) return pending; // Concurrent lookups share the first load.
    const started = (async () => {
      try {
        const listed = await ctx.model?.list?.();
        const items = Array.isArray(listed) ? listed : Array.isArray(asRecord(listed)?.data) ? (asRecord(listed)?.data as unknown[]) : [];
        cache = items.map((item) => asRecord(item)).filter((item): item is Record<string, unknown> => Boolean(item));
      } catch { cache = []; } // The first attempt counts even when the call throws.
      return cache ?? [];
    })();
    pending = started;
    return started;
  };
  return async (providerID: string, id: string) => {
    if (typeof ctx.model?.list !== "function") return undefined;
    const key = `${providerID}/${id}`;
    const find = (entries: Record<string, unknown>[]) => {
      const entry = entries.find((item) => item.providerID === providerID && item.id === id);
      const context = asRecord(entry?.limit)?.context;
      return typeof context === "number" && Number.isInteger(context) && context > 0 ? context : undefined;
    };
    const hit = find(await load());
    if (hit !== undefined) return hit;
    if (attempted.has(key)) return undefined;
    attempted.add(key);
    const reloaded = find(await load(true));
    return reloaded;
  };
}
/**
 * OpenCode v2 plugin entrypoint: registers tool hooks and consumes the event stream.
 */

async function setupHkitOpenCodeV2(ctx?: OpenCode2Context): Promise<() => Promise<void>> {
  const noop = async () => {};
  if (!ctx || isTuiContext(ctx)) return noop;
  if (typeof ctx.tool?.hook !== "function" && typeof ctx.event?.subscribe !== "function") return noop;
  const directory = (typeof ctx.directory === "string" && ctx.directory) || (typeof ctx.worktree === "string" && ctx.worktree) || process.cwd();
  if (!claimLoad(directory)) return noop;
  const { tracer, handlers, noteModel, noteWindow, hasHarnessRoot } = createPluginRuntime(directory, ctx.session);
  const models: V2ModelHooks = { noteModel, noteWindow, lookupWindow: createWindowLookup(ctx) };
  const registrations = await registerV2ToolHooks(ctx, handlers);
  const hasToolHook = typeof ctx.tool?.hook === "function";
  const hasExperimentalIdleHook = hasHarnessRoot && typeof ctx.session?.hook === "function" && typeof ctx.session?.synthetic === "function";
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
            await ctx.session!.synthetic!({ sessionID: sid, text: `<hkit> ${res.reason || STOP_FALLBACK}`, metadata: { source: "hkit", rule_id: res.ruleId || "HG-STOP-NO-RECEIPT" } });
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
  const consuming = consumeV2Events(ctx.event?.subscribe, controller, handlers, tracer, hasToolHook, models);
  return async () => {
    controller.abort();
    for (const reg of registrations) { try { await reg?.dispose?.(); } catch { /* Best-effort disposer cleanup. */ } }
    await consuming;
    if (!hasExperimentalIdleHook) await handlers["session.idle"]();
    else { try { tracer?.finish(); } catch { /* Best-effort telemetry. */ } }
  };
}

export default { id: "hkit.opencode", server: HkitOpenCodePlugin, setup: setupHkitOpenCodeV2 };
