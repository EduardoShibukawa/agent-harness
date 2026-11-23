import {el, empty, page, table} from "../dom.js";
import {count, money} from "../format.js";

export function payouts(detail) {
  const curr = detail.customer.currency;
  const settlements = Array.isArray(detail.settlements) ? detail.settlements : [];
  if (!settlements.length) return page("Payouts", "Reconciled payments and bank settlement.",
    empty("No payments recorded."));
  const settled = settlements.filter(s => s.is_settled_in_bank).length;
  return page("Payouts", "Reconciled payments and bank settlement.",
    el("div", {class: "row spread"},
      el("p", {class: "small muted", role: "status"},
        `${count(settlements.length, "payment")} · ${settled} already paid out to the bank`),
      el("p", {class: "small muted"}, `Billing export · ${detail.as_of_date}`)),
    table(["Invoice", "Paid on", "Payout", "Gross", "Fees / adjustments", "Refunds / chargebacks", "Net"],
      settlements.map(s => [
        el("strong", {class: "mono"}, s.invoice_number),
        el("time", {datetime: s.paid_at}, s.paid_at),
        s.is_settled_in_bank
          ? el("span", {class: "chip good"}, s.payout_date ? `Paid out ${s.payout_date}` : "Paid out")
          : el("span", {class: "chip warning"}, "Pending"),
        money(s.gross_payment_cents, curr), money(Number(s.fee_cents || 0) + Number(s.fee_adjustment_cents || 0), curr),
        money(Number(s.refund_cents || 0) + Number(s.chargeback_cents || 0), curr),
        s.is_settled_in_bank ? money(s.net_settled_cents, curr) : "—",
      ]), [3, 4, 5, 6]));
}
