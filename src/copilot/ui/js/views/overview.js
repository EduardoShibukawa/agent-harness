import {el, empty, link, page, panel} from "../dom.js";
import {count, money} from "../format.js";
import {accountUrl, chatUrl} from "../router.js";
import {segmentBar} from "../components/chart.js";
import {timeline} from "./activity.js";

// Aging buckets in order, with the tone tokens.css paints. Severity, not "good": an overdue balance is
// never green. Recent buckets are amber and the two oldest are red.
const BUCKETS = [
  ["1-30", "1–30 days", "warning"],
  ["31-60", "31–60 days", "warning"],
  ["61-90", "61–90 days", "bad"],
  ["90+", "90+ days", "bad"],
];

const shareOf = (cents, total) => total > 0 ? Math.round(cents * 100 / total) : 0;

// The one next collection step for this account: what to do, why, and where to do it. Every figure
// comes from the detail payload; nothing is guessed.
function nextStep(detail, invoice, contact) {
  const {customer: c, oltp = {}} = detail;
  const state = oltp.runtime_state ?? {};
  const budget = oltp.budget ?? {};
  if (state.churned) {
    return {
      text: "Outreach is locked because the account has churned. Review the balance before any further step.",
      action: ["Review invoices", accountUrl(c.customer_id, "invoices")],
    };
  }
  if (!invoice) {
    return {
      text: "No overdue invoice is open on the current export. Check the activity log before closing the loop.",
      action: ["Open the activity log", accountUrl(c.customer_id, "activity")],
    };
  }
  const amount = money(invoice.effective_outstanding_cents, c.currency);
  if (contact?.email_valid && Number(budget.remaining_cents ?? 0) > 0) {
    return {
      text: `Send a payment link by email to ${contact.name} for ${amount} on invoice ${invoice.number}; ` +
        `the email costs ${money(1, c.currency)}.`,
      action: ["Draft the follow-up", chatUrl(c.customer_id, null, invoice.number, "overview")],
    };
  }
  return {
    text: `Open invoice ${invoice.number} for ${amount} and confirm which outreach options this account ` +
      "still has before contacting anyone.",
    action: ["Review invoice", accountUrl(c.customer_id, "invoices", invoice.number)],
  };
}

export function overview(detail) {
  const c = detail.customer;
  const invoices = Array.isArray(detail.invoices) ? detail.invoices : [];
  const contacts = Array.isArray(detail.contacts) ? detail.contacts : [];
  const invoice = detail.oldest_overdue_invoice ?? null;
  const oltp = detail.oltp ?? {};
  const touches = Array.isArray(oltp.touch_events) ? oltp.touch_events : [];
  const currency = c.currency;
  const buckets = Object.fromEntries(BUCKETS.map(([key]) => [key, 0]));
  for (const item of invoices) {
    if (item?.effective_is_overdue && Object.hasOwn(buckets, item.aging_bucket)) {
      buckets[item.aging_bucket] += Number(item.effective_outstanding_cents) || 0;
    }
  }
  const overdueTotal = BUCKETS.reduce((sum, [key]) => sum + buckets[key], 0);
  const asOf = detail.as_of_date ?? "";
  const clockDay = detail.clock?.current_utc?.slice(0, 10) ?? asOf;
  const openCount = Number(c.open_invoice_count ?? invoices.filter(i => i.effective_outstanding_cents > 0).length);
  const lateCount = Number(c.overdue_invoice_count ?? invoices.filter(i => i.effective_is_overdue).length);
  const step = nextStep(detail, invoice, contacts.find(contact => contact.email_valid));
  const {runtime_state: state = {}} = oltp;
  const [statusText, statusTone] = state.churned ? ["Churned", "bad"]
    : invoice ? ["Needs attention", "bad"] : ["Nothing overdue", "good"];
  const segments = segmentBar(
    BUCKETS.map(([key, name, tone]) => ({label: name, value_cents: buckets[key], tone})),
    {label: "Overdue balance by aging bucket", total: overdueTotal, currency},
  );
  const invoiceListUrl = accountUrl(c.customer_id, "invoices");
  return page("Overview", "Review the next collection decision for this account.",
    // One primary decision first: the invoice the collector must act on, with the recommended step.
    el("section", {class: `panel stack${invoice ? " attention" : ""}`},
      el("div", {class: "row spread"},
        el("div", {class: "row"},
          el("span", {class: `chip ${statusTone}`.trim()}, statusText),
          invoice && el("strong", {class: "mono"}, invoice.number),
          invoice && Number(invoice.days_past_due) > 0 &&
            el("span", {class: "small bad"}, `${invoice.days_past_due} days overdue`)),
        invoice && el("strong", {class: "mono"}, money(invoice.effective_outstanding_cents, currency))),
      el("div", {"data-ui": "step-box"},
        el("div", {class: "stack"},
          el("p", {class: "label"}, "Recommended step"),
          el("p", {}, step.text)),
        el("div", {class: "row"},
          link(step.action[0], step.action[1], {class: "button primary"}),
          step.action[1] !== invoiceListUrl && link("Open invoices", invoiceListUrl)))),
    // Totals stay visible at phone width too (the account bar hides Outstanding there).
    el("dl", {class: "kpis", "aria-label": "Account totals"}, [
      ["Outstanding", money(detail.effective_outstanding_cents, currency), ""],
      ["Overdue", money(detail.effective_overdue_cents, currency), detail.effective_overdue_cents > 0 ? "bad" : ""],
      ["Net settled · 30d", money(c.settled_net_last_30_days_cents, currency), "good"],
    ].map(([term, value, tone]) => el("div", {class: "kpi"}, el("dt", {class: "label"}, term),
      el("dd", {class: `mono ${tone}`.trim()}, value)))),
    // The aging summary reads best at full width: one proportional bar with a legend under it.
    panel(
      el("div", {class: "row spread"},
        el("h2", {}, "Aging breakdown"),
        el("span", {class: "small muted"}, `Total ${money(overdueTotal, currency)}`)),
      empty(asOf ? `Aging as of ${asOf}${clockDay !== asOf ? ` (clock ${clockDay})` : ""}`
        : "Aging follows the current billing export."),
      segments ?? empty("No overdue balance in any aging bucket."),
      el("div", {"data-ui": "seg-legend"}, BUCKETS.map(([key, name, tone]) => el("div", {
        "data-ui": "seg-item",
        title: `${name}: ${money(buckets[key], currency)} (${shareOf(buckets[key], overdueTotal)}% of the overdue balance)`,
      },
        el("span", {"data-ui": "seg-dot", "data-tone": buckets[key] > 0 ? tone : "muted", "aria-hidden": "true"}),
        el("span", {class: "label"}, name),
        // The amount starts its own line so a wrapped legend never splits "$1,893.81 USD" mid-value.
        el("span", {class: "mono", style: "display:block"}, `${money(buckets[key], currency)} (${shareOf(buckets[key], overdueTotal)}%)`))))),
    el("div", {class: "grid"},
      panel(
        el("div", {class: "row spread"},
          el("h2", {}, "Recent activity"),
          link("View log", accountUrl(c.customer_id, "activity"))),
        timeline([...touches].slice(-3).reverse())),
      el("section", {class: "panel stack"},
        el("div", {class: "row spread"},
          el("h2", {}, "Quick actions"),
          el("span", {class: "small muted"},
            `${count(openCount, "open invoice")} · ${count(lateCount, "overdue invoice")}`)),
        el("div", {"data-ui": "action-grid"},
          link("Review invoices", accountUrl(c.customer_id, "invoices"), {class: "button"}),
          link("Contact options", accountUrl(c.customer_id, "contacts"), {class: "button"}),
          link("Bank settlement", accountUrl(c.customer_id, "payouts"), {class: "button"}),
          link("Approval inbox", accountUrl(c.customer_id, "approvals"), {class: "button"})))),
    empty(asOf ? `Billing export · ${asOf}` : "Billing export follows the current snapshot."));
}
