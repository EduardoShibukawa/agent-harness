/**
 * Judge cascade (AH-I002-S08): the cheap judge for long diffs. The diff is split by file into
 * chunks of at most 300 lines; each chunk gets one call to a free model on NVIDIA's
 * OpenAI-compatible API, and the chunk verdicts are combined fail-closed:
 * any `fail` fails, any missing or invalid verdict escalates, confidence is the minimum.
 *
 *   bun scripts/judge_cascade.ts [--model <id>] [--base-url <url>] [--timeout <s>] <input>
 *
 * Usable as `WORKSHOP_JUDGE_CMD` (`mise run judge:cascade`): the input is the last argument,
 * a JSON file whose `diff` field is the unified diff, or a plain diff. Any other JSON is judged
 * as one text. Prints one JSON object on stdout with `verdict`, `confidence`, `reason`, `model`,
 * `files` (the files named by failing chunks) and `chunks`. Bad arguments exit 2 with no stdout.
 *
 * The key comes only from `OPENAI_API_KEY`. It goes in a request header, never in an argument,
 * and every line this script writes is redacted. No child process is started. Only models in
 * `FREE_MODELS` run, on NVIDIA's API or a loopback test server, so the spend is zero.
 */
import { readFileSync } from "node:fs";

export const MAX_CHUNK_LINES = 300;
export const DEFAULT_BASE_URL = "https://integrate.api.nvidia.com/v1";
/** Free models served by NVIDIA's API catalog; the first is the one the `Spec judge` workflow pins. */
export const FREE_MODELS = ["nvidia/nemotron-3-ultra-550b-a55b", "nvidia/nemotron-3.5-lightning-30b-a3b"] as const;
export const DEFAULT_MODEL = FREE_MODELS[0];
/** The pinned model reasons before it answers; a call can take minutes and many tokens. */
const DEFAULT_TIMEOUT_S = 600;
const MAX_TOKENS = 16384;

export interface Part {
  file: string;
  part: number;
  of: number;
  lines: string[];
}
export interface Chunk {
  parts: Part[];
}
export type ChunkVerdict = "pass" | "fail" | "escalate";
export interface ChunkResult {
  files: string[];
  verdict: ChunkVerdict;
  confidence: number;
  reason: string;
  findings: string[];
}

/** The diff split at each `diff --git` header; text before the first header is its own unit. */
export function splitFiles(diff: string): { file: string; lines: string[] }[] {
  const lines = diff.replace(/\n$/, "").split("\n");
  const units: { file: string; lines: string[] }[] = [];
  for (const line of lines) {
    const header = /^diff --git a\/\S+ b\/(\S+)/.exec(line);
    if (header || units.length === 0) units.push({ file: header?.[1] ?? "input", lines: [] });
    units[units.length - 1].lines.push(line);
  }
  return units.filter((u) => u.lines.length > 0);
}

/** Small files share a chunk; a file over the limit is cut into parts of its own. */
export function chunkDiff(diff: string, max = MAX_CHUNK_LINES): Chunk[] {
  const chunks: Chunk[] = [];
  let current: Part[] = [];
  let size = 0;
  const flush = () => {
    if (current.length) chunks.push({ parts: current });
    current = [];
    size = 0;
  };
  for (const unit of splitFiles(diff)) {
    if (unit.lines.length > max) {
      flush();
      const of = Math.ceil(unit.lines.length / max);
      for (let i = 0; i < of; i++) {
        chunks.push({ parts: [{ file: unit.file, part: i + 1, of, lines: unit.lines.slice(i * max, (i + 1) * max) }] });
      }
      continue;
    }
    if (size + unit.lines.length > max) flush();
    current.push({ file: unit.file, part: 1, of: 1, lines: unit.lines });
    size += unit.lines.length;
  }
  flush();
  return chunks;
}

/** Fail-closed combination: any fail fails, anything not pass escalates, confidence is the minimum. */
export function combine(results: ChunkResult[]): { verdict: ChunkVerdict; confidence: number; files: string[] } {
  const confidence = results.length ? Math.min(...results.map((r) => r.confidence)) : 0;
  const failed = results.filter((r) => r.verdict === "fail");
  if (failed.length) return { verdict: "fail", confidence, files: [...new Set(failed.flatMap((r) => r.findings))] };
  if (results.length === 0 || results.some((r) => r.verdict !== "pass")) return { verdict: "escalate", confidence, files: [] };
  return { verdict: "pass", confidence, files: [] };
}

/** The key and anything shaped like a provider key, replaced before any text leaves the script. */
export function redact(text: string, key = process.env.OPENAI_API_KEY ?? ""): string {
  let out = key.length >= 4 ? text.split(key).join("[REDACTED]") : text;
  out = out.replace(/\b(nvapi-|sk-(?:or-|proj-)?)[A-Za-z0-9_-]{8,}/g, "[REDACTED]");
  return out.replace(/Bearer\s+\S+/g, "Bearer [REDACTED]");
}

/** The last balanced JSON object in a text that has `verdict`, skipping reasoning and fences. */
export function verdictJson(text: string): Record<string, unknown> | null {
  const body = text.replace(/<think>[\s\S]*?<\/think>/g, "");
  let found: Record<string, unknown> | null = null;
  for (let start = body.indexOf("{"); start >= 0; start = body.indexOf("{", start + 1)) {
    let depth = 0;
    let inString = false;
    for (let i = start; i < body.length; i++) {
      const c = body[i];
      if (inString) {
        if (c === "\\") i++;
        else if (c === '"') inString = false;
      } else if (c === '"') inString = true;
      else if (c === "{") depth++;
      else if (c === "}" && --depth === 0) {
        try {
          const obj = JSON.parse(body.slice(start, i + 1));
          if (obj && typeof obj === "object" && "verdict" in obj) found = obj;
        } catch {}
        break;
      }
    }
  }
  return found;
}

/** One chunk's answer; anything malformed escalates with confidence 0. */
export function parseChunk(chunk: Chunk, text: string): ChunkResult {
  const files = chunk.parts.map((p) => p.file);
  const raw = verdictJson(text);
  const verdict = raw?.verdict;
  const confidence = raw?.confidence;
  if (!raw || !["pass", "fail"].includes(verdict as string) || typeof confidence !== "number" || !(confidence >= 0 && confidence <= 1)) {
    return { files, verdict: "escalate", confidence: 0, reason: "no valid verdict in the model's answer", findings: [] };
  }
  const named = Array.isArray(raw.findings) ? raw.findings.map((f: any) => String(f?.file ?? "")).filter((f) => files.includes(f)) : [];
  const findings = verdict === "fail" ? (named.length ? [...new Set(named)] : files) : [];
  return { files, verdict: verdict as ChunkVerdict, confidence, reason: String(raw.reason ?? "").slice(0, 300), findings };
}

export function prompt(chunk: Chunk): string {
  const body = chunk.parts
    .map((p) => (p.of > 1 ? `(file ${p.file}, part ${p.part} of ${p.of})\n` : "") + p.lines.join("\n"))
    .join("\n");
  return [
    "Review this part of a unified diff. It may be one piece of a larger change: names defined elsewhere are not defects.",
    'Answer "fail" only for a definite defect in the added lines: wrong logic, a security hole, broken code. Style is not a defect.',
    'Answer with one JSON object and nothing else: {"verdict":"pass"|"fail","confidence":<0..1>,"reason":"<one sentence>","findings":[{"file":"<path from the diff>","problem":"<one sentence>"}]}',
    "",
    body,
  ].join("\n");
}

export interface Options {
  model: string;
  baseUrl: string;
  timeoutS: number;
  input: string;
}

/** Validated options; throws with a message on bad arguments, an unlisted model or a missing key. */
export function parseArgs(argv: string[]): Options {
  const opts: Options = { model: DEFAULT_MODEL, baseUrl: DEFAULT_BASE_URL, timeoutS: DEFAULT_TIMEOUT_S, input: "" };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--model") opts.model = argv[++i] ?? "";
    else if (a === "--base-url") opts.baseUrl = argv[++i] ?? "";
    else if (a === "--timeout") opts.timeoutS = Number(argv[++i]);
    else if (a.startsWith("--")) throw new Error(`unknown flag ${a}`);
    else opts.input = a;
  }
  if (!(FREE_MODELS as readonly string[]).includes(opts.model)) {
    throw new Error(`model ${JSON.stringify(opts.model)} is not in the free-model allowlist (${FREE_MODELS.join(", ")})`);
  }
  const loopback = /^http:\/\/(127\.0\.0\.1|localhost)(:\d+)?\//.test(opts.baseUrl + "/");
  if (opts.baseUrl !== DEFAULT_BASE_URL && !loopback) throw new Error("base URL must be NVIDIA's API or a loopback test server");
  if (!(opts.timeoutS > 0)) throw new Error("--timeout must be a positive number of seconds");
  if (!opts.input) throw new Error("missing input file");
  if (!process.env.OPENAI_API_KEY) throw new Error("OPENAI_API_KEY is not set");
  return opts;
}

/** The diff from the input file: a JSON `diff` field, any other JSON as text, or the raw file. */
export function readInput(path: string): string {
  const text = readFileSync(path, "utf8");
  try {
    const data = JSON.parse(text);
    return typeof data?.diff === "string" ? data.diff : JSON.stringify(data, null, 2);
  } catch {
    return text;
  }
}

async function callModel(opts: Options, chunk: Chunk): Promise<ChunkResult> {
  try {
    const res = await fetch(`${opts.baseUrl.replace(/\/$/, "")}/chat/completions`, {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${process.env.OPENAI_API_KEY}` },
      body: JSON.stringify({ model: opts.model, temperature: 0, max_tokens: MAX_TOKENS, messages: [{ role: "user", content: prompt(chunk) }] }),
      signal: AbortSignal.timeout(opts.timeoutS * 1000),
    });
    if (!res.ok) {
      await res.body?.cancel();
      throw new Error(`API answered ${res.status}`);
    }
    const data: any = await res.json();
    const choice = data?.choices?.[0];
    const content = String(choice?.message?.content ?? "");
    const result = parseChunk(chunk, content);
    if (result.verdict === "escalate") {
      const reasoning = String(choice?.message?.reasoning_content ?? choice?.message?.reasoning ?? "").length;
      result.reason += ` (finish_reason ${choice?.finish_reason ?? "none"}, ${content.length} answer chars, ${reasoning} reasoning chars)`;
    }
    return result;
  } catch (e) {
    const files = chunk.parts.map((p) => p.file);
    return { files, verdict: "escalate", confidence: 0, reason: redact(`call failed: ${(e as Error).message}`), findings: [] };
  }
}

export async function judge(opts: Options) {
  const chunks = chunkDiff(readInput(opts.input));
  const results: ChunkResult[] = [];
  for (const chunk of chunks) results.push(await callModel(opts, chunk));
  const { verdict, confidence, files } = combine(results);
  const notes = results.filter((r) => r.verdict !== "pass").map((r) => `${r.files.join(", ")}: ${r.reason}`);
  const reason = verdict === "pass" ? `${chunks.length} chunk(s) passed` : `${verdict}: ${notes.join("; ")}`;
  return {
    verdict,
    confidence,
    reason: redact(reason).slice(0, 1000),
    model: opts.model,
    files,
    chunks: results.map((r) => ({ files: r.files, verdict: r.verdict, confidence: r.confidence, reason: redact(r.reason) })),
  };
}

if (import.meta.main) {
  let opts: Options;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (e) {
    console.error(redact(`judge_cascade: ${(e as Error).message}`));
    process.exit(2);
  }
  console.log(redact(JSON.stringify(await judge(opts))));
}
