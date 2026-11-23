import {el, empty, table} from "../dom.js";
import {money} from "../format.js";

const SPLIT_ITEMS = [
  ["Net settled", "net_cents", "emerald"],
  ["Pending", "pending_cents", "amber"],
  ["Deductions", "deductions_cents", "red"],
];

// A chart item names a tool tone; the bar only ever carries the four tokens.css tones, so no colour
// is written here (tokens.css is the single source of every colour).
const TONES = {
  emerald: "good", green: "good", good: "good",
  amber: "warning", warning: "warning",
  red: "bad", rose: "bad", bad: "bad",
  indigo: "indigo",
};
const toneOf = item => TONES[String(item?.tone ?? "").toLowerCase()] ?? "indigo";
const share = (cents, total) => total > 0 ? Math.round((Number(cents) || 0) * 100 / total) : 0;

// One proportional, multi-tone bar: every part carries its own width, a text title with the label and
// the amount, and a data-tone the stylesheet paints. Non-zero parts only; null when nothing is left.
export function segmentBar(items, {label, total, currency = "USD"} = {}) {
  const parts = (Array.isArray(items) ? items : [])
    .filter(item => Number(item?.value_cents) > 0)
    .map(item => ({
      source: item,
      cents: Number(item.value_cents),
      text: item.value_label ?? money(item.value_cents, currency),
      tone: toneOf(item),
    }));
  if (!parts.length) return null;
  const whole = Number(total) > 0 ? Number(total) : parts.reduce((sum, part) => sum + part.cents, 0);
  return el("div", {"data-ui": "seg-bar", role: "img", "aria-label": label, style: "display:flex;overflow:hidden"},
    parts.map(part => el("span", {
      "data-ui": "seg-part",
      "data-tone": part.tone,
      "aria-hidden": "true",
      title: `${part.source.label}: ${part.text} (${share(part.cents, whole)}%)`,
      style: `flex:${part.cents} 1 0`,
    })));
}

// One renderer for the legacy chart spec (spec.type) and chart/1 (payload.kind). Server-supplied
// `*_label` strings are preferred: the browser never recomputes a grounded money figure.
export function chart(spec) {
  const kind = spec?.kind ?? spec?.type;
  const split = kind === "settlement_split";
  if (!split && kind !== "horizontal_bars") return null;
  const total = split ? (spec.total_cents ?? spec.gross_cents) : spec.total_cents;
  const currency = spec.currency ?? "USD";
  const items = split
    ? (Array.isArray(spec.items) && spec.items.length ? spec.items : SPLIT_ITEMS.map(([label, field, tone]) => ({
        label, value_cents: spec[field] ?? 0, tone, pct: total > 0 ? (spec[field] ?? 0) * 100 / total : 0,
      })))
    : (spec.items ?? []);
  const footer = spec.footer ?? {label: spec.footer_label, value: spec.footer_value};
  return el("figure", {class: "panel stack", "data-block-type": "chart"},
    el("figcaption", {}, el("strong", {}, spec.title ?? ""),
      empty(`${split ? "Gross" : "Total"} · ${spec.total_label ?? money(total, currency)}`)),
    segmentBar(items, {label: `${spec.title ?? "Chart"} by category`, total, currency}),
    // Every label and amount stays on the page as text: the bar is never the only encoding (UX-15).
    el("div", {class: "bars"}, items.map(item => el("div", {class: "row spread"},
      el("span", {}, item.label),
      el("span", {class: "mono"}, item.value_label ?? money(item.value_cents, currency))))),
    split && empty(`Refunds ${spec.refunds_label ?? money(spec.refunds_cents, currency)} · ` +
      `Chargebacks ${spec.chargebacks_label ?? money(spec.chargebacks_cents, currency)}`),
    footer?.label && empty(`${footer.label} · ${footer.value}`));
}

// chart/1: the figure plus its accessible equivalents. The summary is plain text (no colour-only
// encoding) and the `<details>` data table is reachable and operable by keyboard.
export function renderChartBlock(payload) {
  const figure = chart(payload);
  if (!figure) {
    return el("section", {class: "panel stack", "data-block-fallback": "unknown_chart_kind"},
      el("p", {class: "label"}, "Unsupported chart"), el("p", {}, payload?.summary ?? "No chart details supplied."));
  }
  const items = Array.isArray(payload.items) ? payload.items : [];
  const currency = payload.currency ?? "USD";
  const rows = items.map(item => [
    item.label,
    item.value_label ?? money(item.value_cents, currency),
    `${Math.round(item.pct || 0)}%`,
  ]);
  figure.append(
    // The bars already show every label and value: the summary is for screen readers only (UX-24).
    el("p", {class: "chart-summary sr-only"}, payload.summary),
    el("details", {class: "chart-data"},
      el("summary", {}, "View data table"),
      table(["Category", `Value (${currency})`, "Share"], rows)),
  );
  return figure;
}
