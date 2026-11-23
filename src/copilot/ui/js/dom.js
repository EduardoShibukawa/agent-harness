// Insert server/user data as text nodes only. No HTML interpolation.
export function el(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) {
    if (value == null || value === false) continue;
    if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else node.setAttribute(name, value === true ? "" : value);
  }
  node.append(...children.flat(Infinity).filter(value => value != null && value !== false));
  return node;
}

export const button = (label, onclick, attrs = {}) => el("button", {type: "button", onclick, ...attrs}, label);
export const link = (label, href, attrs = {}) => el("a", {href, "data-route": "", ...attrs}, label);
export const empty = text => el("p", {class: "muted"}, text);
// The dismiss control of the transient toast: a real <button> (Space/Enter work natively, no keydown shim).
export const noticeClose = onclick => el("button",
  {type: "button", class: "notice-close", "aria-label": "Dismiss notification", onclick}, "×");
export const loading = text => el("p", {role: "status", class: "muted"}, text);
// The placeholder a route shows while its data loads: the chrome stays still and one line pulses.
export const viewLoading = (label = "Loading…") => el("div",
  {class: "page stack view-loading", role: "status"},
  el("p", {class: "muted"}, label));
export const panel = (...children) => el("section", {class: "panel stack"}, children);
// The topbar owns the single <h1> (the customer name) on account/chat routes, so the view title is a
// level below it. On non-account routes (recent/home/missing/error/loading) the topbar has no <h1>,
// so pageH1 supplies the document's single heading instead. Exactly one <h1> per route either way.
const pageHeading = (level, title, subtitle, children) => el("section", {class: "page stack"},
  el("header", {}, el("p", {class: "label"}, "Account workspace"),
    el(level, level === "h1" ? {} : {class: "page-title"}, title), empty(subtitle)), ...children);
export const page = (title, subtitle, ...children) => pageHeading("h2", title, subtitle, children);
export const pageH1 = (title, subtitle, ...children) => pageHeading("h1", title, subtitle, children);

export function errorPanel(error, retry) {
  return el("div", {class: "feedback stack", role: "alert"},
    el("p", {}, error.message), retry && button("Try again", retry));
}

export function fields(entries) {
  return el("dl", {class: "fields"}, entries.map(([key, value]) => [
    el("dt", {class: "muted"}, key), el("dd", {}, value ?? "—"),
  ]));
}

// `rows` contains DOM nodes or text. Label cells on narrow screens without duplicating content.
export function table(labels, rows, moneyCols = []) {
  return el("div", {class: "table-wrap"}, el("table", {class: "data-table responsive"},
    el("thead", {}, el("tr", {}, labels.map((label, i) =>
      el("th", {scope: "col", class: moneyCols.includes(i) ? "amount" : null}, label)))),
    el("tbody", {}, rows.map(row => el("tr", {}, row.map((cell, i) =>
      el("td", {"data-label": labels[i], class: moneyCols.includes(i) ? "amount" : null}, cell)))))));
}
