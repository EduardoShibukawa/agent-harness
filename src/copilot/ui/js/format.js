const amount = new Intl.NumberFormat("en-US", {minimumFractionDigits: 2, maximumFractionDigits: 2});
// One money style on every panel, the same as the chat answers (fmt_money): "$3,779.06 USD".
export function money(cents, currency = "USD") {
  if (cents == null) return "—";
  return `$${amount.format(Number(cents) / 100)} ${currency}`;
}

// Ranking only (never displayed): CAD cents on the USD scale with the export's fixed rate.
export const usdEquivalentCents = (cents, currency, usdCad) =>
  currency === "CAD" && Number(usdCad) > 0 ? Number(cents) / Number(usdCad) : Number(cents);
// UTC is for audit views only (system panel, budget ledger); every other panel shows local time.
export const utc = value => value ? String(value).replace("T", " ").replace(/Z$/, " UTC") : "—";
const localFormats = new Map();
// "Mon 31 Mar 2031 09:05 MDT" (the chat's style): the collector's own zone, or `timeZone` (a contact's).
export function localTime(value, timeZone) {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return String(value);
  const key = timeZone || "";
  if (!localFormats.has(key)) {
    try {
      localFormats.set(key, new Intl.DateTimeFormat("en-US", {weekday: "short", day: "2-digit", month: "short",
        year: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23", timeZoneName: "short",
        ...(timeZone ? {timeZone} : {})}));
    } catch {
      return localTime(value);  // unknown zone: the collector's own
    }
  }
  const part = Object.fromEntries(localFormats.get(key).formatToParts(date).map(p => [p.type, p.value]));
  return `${part.weekday} ${part.day} ${part.month} ${part.year} ${part.hour}:${part.minute} ${part.timeZoneName}`;
}
// The sidebar footer is one row: a compact clock, never the whole "Mon 31 Mar 2031 11:00 -03" line.
export function shortTime(value) {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return String(value);
  try {
    return new Intl.DateTimeFormat("en-US", {hour: "2-digit", minute: "2-digit", hourCycle: "h23", timeZoneName: "short"})
      .format(date);
  } catch {
    return String(value);
  }
}
// A ledger key (inv_…, con_…, pay_…) never reaches a collector: show the fallback instead.
const INTERNAL_REF = /(?:^|[^a-z0-9])(?:inv|con|conv|pay|po|tch|apr|lnk|pln|apo|rpay|sch|cus)_[a-z0-9]+/i;
export const humanizeId = (value, fallback = "—") => {
  const text = String(value ?? "").trim();
  return text && !INTERNAL_REF.test(text) ? text : fallback;
};
// "1 entry", "2 entries", "0 reminders".
export const count = (n, one, many = `${one}s`) => `${n} ${Number(n) === 1 ? one : many}`;
export const label = value => String(value ?? "—").replaceAll("_", " ");
// One name per mechanism, the same as the answers and charts (src/copilot/tools/base.py MECHANISM_LABELS).
const MECHANISMS = {email: "Email", sms: "SMS", outbound_call: "Call", invoice_reminder: "Built-in reminder email",
  altpay_model: "Model time"};
export const mechanismLabel = value => MECHANISMS[value] ?? label(value);
// "ignored" reads as a final verdict seconds after a send: say what is known instead.
export const outcomeLabel = value => (value === "ignored" || value === "none") ? "no reply yet" : label(value);
// Collection status comes from the money (days past due); the relationship (complaints, churn) is a
// separate badge, so an account 90+ days late never gets a green badge.
export function collectionStatus(maxDaysPastDue, overdueCents, outstandingCents, short = false) {
  if (overdueCents > 0) {
    const days = Number(maxDaysPastDue) || 0;
    const text = days > 90 ? (short ? "90+ days" : "90+ days overdue") : (short ? `${days}d late` : `${days} days overdue`);
    return [text, days > 30 ? "bad" : "warning"];
  }
  return outstandingCents > 0 ? ["Current", "good"] : ["Paid up", "good"];
}
export const relationshipBadge = state => state.churned ? ["Churned", "bad"]
  : state.complaints_count ? [`${state.complaints_count} complaint(s)`, "warning"] : null;
export const maxOverdueDays = invoices => Math.max(0, ...invoices
  .filter(i => i.effective_is_overdue && i.effective_outstanding_cents > 0).map(i => Number(i.days_past_due) || 0));
export const invoiceStatus = invoice => !invoice.effective_outstanding_cents ? ["Settled", "good"]
  : invoice.effective_is_overdue ? [`${invoice.days_past_due}d overdue`, "bad"] : ["Current", ""];
export function parsedList(json) {
  try { const data = JSON.parse(json); return Array.isArray(data) ? data : []; }
  catch { return []; }
}
