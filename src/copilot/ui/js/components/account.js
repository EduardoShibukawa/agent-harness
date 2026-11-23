import {button, el, fields, link} from "../dom.js";
import {collectionStatus, humanizeId, maxOverdueDays, money, relationshipBadge} from "../format.js";
import {accountUrl, chatUrl, tabs} from "../router.js";
import {dialog} from "./dialog.js";

export function accountHeader(detail, route, actions, menu) {
  const c = detail.customer;
  const [status, color] = accountCollectionStatus(detail);
  const relation = relationshipBadge(detail.oltp.runtime_state);
  return [menu, el("div", {class: "bar-identity"},
    el("h1", {class: "truncate", title: c.name}, c.name),
    el("span", {class: `bar-meta chip ${color}`}, el("span", {class: "dot", "data-tone": color, "aria-hidden": "true"}),
      status),
    relation && el("span", {class: `bar-meta chip ${relation[1]}`}, relation[0])),
  el("div", {class: "bar-balances small"}, el("span", {class: "bar-outstanding"}, "Outstanding ", el("strong", {class: "mono"},
    money(detail.effective_outstanding_cents, c.currency))), el("span", {class: detail.effective_overdue_cents > 0 ? "bad" : ""},
    "Overdue ", el("strong", {class: "mono"}, money(detail.effective_overdue_cents, c.currency)))),
  link("Ask Copilot", chatUrl(c.customer_id, null, route.invoice, route.tab), {class: "button"}),
  button("⋯", () => openSettings(detail, actions), {"aria-label": "More account details"})];
}

export const accountCollectionStatus = detail => collectionStatus(
  maxOverdueDays(detail.invoices), detail.effective_overdue_cents, detail.effective_outstanding_cents);

function openSettings(detail, actions) {
  const {customer: c, oltp} = detail;
  const state = oltp.runtime_state;
  const box = dialog("Account details");
  const select = el("select", {disabled: Boolean(state.churned), "aria-label": "Reminder cadence"},
    ["off", "gentle", "standard", "firm"].map(option => el("option", {value: option}, option)));
  select.value = state.reminder_schedule;
  box.content.append(fields([
    ["Segment", c.segment], ["Country", c.country],
    ["Currency", c.currency], ["Legacy code", humanizeId(c.legacy_code)], ["Average days to pay", c.avg_days_to_pay],
    ["Collection status", accountCollectionStatus(detail)[0]],
    ["Relationship", (relationshipBadge(state) ?? ["No complaints"])[0]], ["Outstanding", money(detail.effective_outstanding_cents, c.currency)],
    ["Overdue", money(detail.effective_overdue_cents, c.currency)],
    ["Auto-Pay", state.autopay_enrolled ? "Enrolled" : "Not enrolled"],
    ["Weekly manual touches", `${oltp.manual_touches_this_week}/2`],
    ["SMS opt-out", state.opted_out_sms ? "Yes" : "No"], ["Notes", c.notes],
  ]), el("div", {class: "row"}, select, button("Save cadence", async () => {
    if (select.value === state.reminder_schedule) return;
    await actions.mutate("Reminder cadence updated", `/altpay/reminders/${encodeURIComponent(c.customer_id)}`,
      {schedule: select.value}, "PUT", box);
  }, {disabled: Boolean(state.churned)})), link("View activity", accountUrl(c.customer_id, "activity")));
  box.show();
}

// The label a tab announces, plus the count a badge shows (overdue invoices, approvals waiting).
const tabText = tab => tab[0].toUpperCase() + tab.slice(1);
const tabWord = tab => (tab === "invoices" ? "overdue" : "pending");

export function domainTabs(route, counts = {}) {
  const nodes = tabs.map(tab => {
    const text = tabText(tab);
    const n = Number(counts[tab]) || 0;
    return link([text, el("span", {class: "tab-count", "data-count": tab, hidden: !n}, String(n))],
      accountUrl(route.customer, tab), {
        role: "tab", id: `tab-${tab}`, "aria-selected": String(route.tab === tab),
        "aria-controls": "view", tabindex: route.tab === tab ? 0 : -1, class: "tab",
        "aria-label": n ? `${text}, ${n} ${tabWord(tab)}` : null,
      });
  });
  const group = el("nav", {role: "tablist", "aria-label": "Account domains", class: "tabs", onkeydown: event => {
    const i = nodes.indexOf(event.target);
    if (i < 0) return;
    const next = {ArrowLeft: (i + nodes.length - 1) % nodes.length, ArrowRight: (i + 1) % nodes.length,
      Home: 0, End: nodes.length - 1}[event.key];
    if (next == null && event.key !== " ") return;
    event.preventDefault();
    nodes[next ?? i].click();
  }}, nodes);
  return group;
}

// Counts arrive after the account detail and the approvals inbox: update the tabs in place, never re-render.
export function setTabCounts(group, counts) {
  for (const [tab, value] of Object.entries(counts)) {
    const badge = group.querySelector(`[data-count="${tab}"]`);
    if (!badge) continue;
    const n = Number(value) || 0;
    badge.textContent = n ? String(n) : "";
    badge.hidden = !n;
    const node = group.querySelector(`#tab-${tab}`);
    if (node) node.setAttribute("aria-label", n ? `${tabText(tab)}, ${n} ${tabWord(tab)}` : tabText(tab));
  }
}
