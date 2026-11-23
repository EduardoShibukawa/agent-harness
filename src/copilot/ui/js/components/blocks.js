// Versioned block registry. Rendering is a pure projection: a block never carries authority,
// never calls an approval endpoint and never widens what the collector can do.
import {el, empty} from "../dom.js";
import {money} from "../format.js";
import {markdown} from "./markdown.js";
import {renderChartBlock} from "./chart.js";
import {renderTableBlock} from "./table.js";

export const BLOCK_SCHEMA = "blocks/1";
const registry = new Map();
const key = (type, version) => `${type}/${version}`;

export function register(type, version, render) {
  registry.set(key(type, version), render);
}

export function registeredBlocks() {
  return [...registry.keys()].sort();
}

export function fallbackText(block) {
  const payload = block?.payload ?? {};
  if (typeof payload.summary === "string" && payload.summary) return payload.summary;
  if (typeof payload.text === "string" && payload.text) return payload.text;
  if (typeof payload.title === "string" && payload.title) return payload.title;
  try { return JSON.stringify(payload); } catch { return "No readable details were supplied."; }
}

export function fallbackRenderer(block, reason = "unknown_type") {
  // Always accessible: an unknown shape becomes labelled text, never a blank panel or an exception.
  try {
    return el("section", {class: "panel stack", role: "note", "data-block-fallback": reason},
      el("p", {class: "label"}, "Unsupported content"),
      el("p", {}, fallbackText(block)),
      empty("This item uses a format this workspace cannot draw; the information is shown as text."));
  } catch {
    return el("p", {"data-block-fallback": reason}, String(fallbackText(block)));
  }
}

export function describeBlock(block) {
  const type = block?.type;
  const version = block?.version;
  if (!block || typeof block !== "object" || typeof type !== "string") {
    return {renderable: false, reason: "unknown_type", summary: fallbackText(block)};
  }
  if (!registry.has(key(type, version))) {
    return {
      renderable: false,
      reason: registry.has(key(type, 1)) || [...registry.keys()].some(k => k.startsWith(`${type}/`))
        ? "unknown_version" : "unknown_type",
      summary: fallbackText(block),
    };
  }
  return {renderable: true, reason: null, summary: fallbackText(block)};
}

export function resolveRenderer(type, version) {
  return registry.get(key(type, version)) ?? fallbackRenderer;
}

export function renderBlock(block) {
  const info = describeBlock(block);
  if (!info.renderable) return fallbackRenderer(block, info.reason);
  try {
    const node = resolveRenderer(block.type, block.version)(block.payload ?? {}, block);
    return node ?? fallbackRenderer(block, "empty_renderer");
  } catch {
    return fallbackRenderer(block, "renderer_error");
  }
}

export function blockByType(document, type) {
  const blocks = Array.isArray(document?.blocks) ? document.blocks : [];
  return blocks.find(block => block?.type === type) ?? null;
}

export function blocksByType(document, type) {
  const blocks = Array.isArray(document?.blocks) ? document.blocks : [];
  return blocks.filter(block => block?.type === type);
}

export function renderBlockDocument(document, {types} = {}) {
  if (document?.schema !== BLOCK_SCHEMA || !Array.isArray(document.blocks)) {
    return [el("section", {"data-block-fallback": "invalid_document"},
      String(document?.answer ?? "This content cannot be displayed."))];
  }
  return document.blocks
    .filter(block => !types || types.includes(block?.type))
    .map(renderBlock);
}

export function kpiBlock(id, items) {
  return {id, type: "kpi", version: 1, payload: {items}};
}

// A wide block scrolls inside its own wrapper and that wrapper is keyboard reachable, so a 375 px
// phone scrolls the table instead of widening `.message` (UX-26, WCAG 2.1.1).
function scrollableTable(node) {
  const wrap = node?.querySelector?.(".table-wrap");
  wrap?.setAttribute("tabindex", "0");
  wrap?.setAttribute("role", "region");
  wrap?.setAttribute("aria-label", "Scrollable table");
  return node;
}

// Built-ins. Text stays markdown (the answers emit markdown, never HTML); the receipt keeps the
// exact chat cost line; the approval block is an inert summary of a frozen draft.
register("text", 1, payload => markdown(payload.text ?? ""));
register("receipt", 1, payload => el("p", {class: "mono small muted", "data-block-type": "receipt"},
  `${money(payload.cost_cents)} model cost · ${payload.elapsed_ms} ms`));
register("chart", 1, payload => renderChartBlock(payload));
register("table", 1, payload => scrollableTable(renderTableBlock(payload)));
register("kpi", 1, payload => el("dl", {class: "kpis", "aria-label": "Account totals", "data-block-type": "kpi"},
  (payload.items ?? []).map(item => el("div", {class: "kpi"}, el("dt", {class: "label"}, item.label),
    el("dd", {class: `mono ${item.tone ?? ""}`}, item.value)))));
register("approval", 1, payload => el("section", {class: "panel stack", "data-block-type": "approval"},
  el("p", {class: "label"}, "Prepared action · read only"),
  el("strong", {}, payload.title ?? ""),
  payload.summary && el("p", {}, payload.summary),
  empty("Use the approval card below to decide. This summary never sends anything.")));

// Suggestions ("Draft it" on a preview, "X or Y?" chips): inert labels here. The conversation view turns them into
// buttons on the latest answer only; a click sends the canonical phrase as the next message,
// so it is exactly as safe as typing it (SPEC-004 §routing).
export function suggestionItems(payload) {
  return (Array.isArray(payload?.items) ? payload.items : [])
    .filter(item => typeof item?.label === "string" && typeof item?.message === "string" && item.label && item.message)
    .slice(0, 6);
}
register("suggestions", 1, payload => el("p", {class: "small muted", "data-block-type": "suggestions"},
  `Suggested: ${suggestionItems(payload).map(item => item.label).join(" · ")}`));

// Degradation path for a message that predates the server-side projection (e.g. a cached snapshot).
// The server normally supplies `blocks`; this only keeps an old browser snapshot non-blank.
export function legacyBlockDocument(message) {
  let actions = [];
  try { actions = JSON.parse(message.actions_json || "[]"); } catch { actions = []; }
  if (!Array.isArray(actions)) actions = [];
  const charts = actions.filter(a => a?.tool === "chart_snapshot").flatMap(a => a.charts ?? []);
  const draft = actions.find(a => a?.tool === "pending_approval")?.pending_approval;
  const blocks = [{id: "text-1", type: "text", version: 1, payload: {text: message.content ?? ""}}];
  charts.forEach((spec, i) => blocks.push({
    id: spec.id ?? `chart-${i}`, type: "chart", version: 1, payload: {...spec, kind: spec.type ?? spec.kind},
  }));
  if (draft) blocks.push({
    id: "approval-1", type: "approval", version: 1,
    payload: {approval_id: draft.approval_id, title: draft.title, summary: draft.summary,
      cost_cents: draft.cost_cents, state: draft.state ?? "open"},
  });
  blocks.push({
    id: "receipt-1", type: "receipt", version: 1,
    payload: {cost_cents: message.model_cost_cents ?? 0, elapsed_ms: message.elapsed_ms ?? 0, tools: []},
  });
  return {schema: BLOCK_SCHEMA, blocks};
}
