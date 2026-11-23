import {el, table} from "../dom.js";

// table/1: the server supplies the columns, the rows and the already formatted money labels.
// A cell may carry a `<key>_label` string; it wins over the raw number so no browser locale math
// can disagree with the tool result shown in the answer.
export function renderTableBlock(payload) {
  const columns = Array.isArray(payload.columns) ? payload.columns : [];
  const rows = Array.isArray(payload.rows) ? payload.rows : [];
  const moneyCols = columns.map((c, i) => c.kind === "money" ? i : -1).filter(i => i >= 0);
  const labels = columns.map(c => c.label ?? c.key);
  const body = rows.map(row => columns.map(column => {
    const cell = row?.[column.key];
    return row?.[`${column.key}_label`] ?? (cell == null ? "—" : cell);
  }));
  if (payload.total && typeof payload.total === "object") {
    body.push(columns.map(column =>
      payload.total[`${column.key}_label`] ?? payload.total[column.key] ?? "—"));
  }
  return el("section", {class: "panel stack", "data-block-type": "table"},
    payload.title && el("h3", {}, payload.title), table(labels, body, moneyCols));
}
