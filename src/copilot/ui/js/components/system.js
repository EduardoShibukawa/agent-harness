import {request} from "../api.js";
import {button, el, empty, errorPanel, fields, loading, table} from "../dom.js";
import {count, label, localTime, mechanismLabel, money, utc} from "../format.js";
import {dialog} from "./dialog.js";

// UX-18/UX-20: named mechanisms, "1 entry" / "2 entries", account names and the collector's local time.
export const spendRows = byMechanism => Object.entries(byMechanism ?? {}).map(([key, value]) =>
  [mechanismLabel(key), `${money(value.spent_cents)} · ${count(value.count, "entry", "entries")}`]);
export const budgetEntryRows = (entries, names = {}) => (entries ?? []).map(e =>
  [localTime(e.created_at_utc), mechanismLabel(e.mechanism),
    e.customer_id ? (names[e.customer_id] ?? "Unknown account") : "—", money(e.cost_cents)]);

// W4.2C: plain-language unit economics. All money is already integer cents in the API response,
// so we only ever format it through money() — no arithmetic or currency handling in the browser.
export const unitEconomicsRows = ops => {
  const o = ops ?? {};
  const pct = bps => `${Math.round((bps ?? 0) / 100)}%`;
  return [
    ["Spent so far this week", money(o.spent_cents ?? 0)],
    ["Expected spend by Sunday", money(o.projected_spend_cents ?? 0)],
    ["Money collected", money(o.collected_cents ?? 0)],
    ["Cost for each dollar collected", money(o.cost_per_dollar_collected_cents ?? 0)],
    ["Model cost per reply", money(o.model_cost_per_turn_cents ?? 0)],
    ["Replies handled without the model", `${o.deterministic_turn_pct ?? 0}%`],
    ["Drafts the collector approved", pct(o.approval_rate_bps)],
    ["Accounts one manual message from a complaint", count(o.customers_at_two_touches ?? 0, "account", "accounts")],
  ];
};

export function systemDialog(actions) {
  const box = dialog("System");
  async function load() {
    box.content.replaceChildren(loading("Loading clock and budget…"));
    try {
      const [health, budget, accounts, ops] = await Promise.all(
        [request("/health"), request("/altpay/budget"),
          request("/api/customers").catch(() => ({customers: []})),
          request("/api/ops/summary").catch(() => ({}))]);
      if (!box.node.open) return;
      const names = Object.fromEntries((accounts.customers ?? []).map(c => [c.customer_id, c.name]));
      const advance = (unit, amount) => actions.mutate(
        result => `Clock: ${localTime(result.current_utc)} · ${count(result.dispatched_reminders?.length ?? 0, "reminder")} · ${
          count(result.dispatched_scheduled_messages?.length ?? 0, "scheduled message")} dispatched.`,
        "/altpay/clock", {[unit]: amount}, "POST", box);
      const spend = spendRows(budget.by_mechanism);
      box.content.replaceChildren(
        fields([["Status", health.status], ["AltPay", label(health.altpay_mode)], ["Model", health.llm_mode],
          ["Virtual clock", `${localTime(health.current_utc)} (${utc(health.current_utc)})`], ["Budget week", budget.week_start],
          ["Weekly limit", money(budget.weekly_limit_cents)], ["Spent", money(budget.spent_cents)],
          ["Remaining", money(budget.remaining_cents)]]),
        el("div", {class: "row"}, button("Advance +1h", () => advance("advance_hours", 1)),
          button("Advance +1d", () => advance("advance_days", 1))),
        el("h3", {}, "Spend by mechanism"),
        spend.length ? fields(spend) : empty("No spend this week."),
        el("h3", {}, "Recent budget entries"),
        budget.recent_entries?.length
          ? table(["Time", "Mechanism", "Account", "Cost"], budgetEntryRows(budget.recent_entries, names), [3])
          : empty("No entries this week."),
        el("h3", {}, "Unit economics"),
        fields(unitEconomicsRows(ops)));
    } catch (error) {
      if (box.node.open) box.content.replaceChildren(errorPanel(error, load));
    }
  }
  box.show();
  void load();
}
