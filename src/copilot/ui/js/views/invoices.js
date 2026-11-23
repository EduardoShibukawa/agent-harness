import {button, el, empty, fields, link, page, table} from "../dom.js";
import {count, invoiceStatus, money} from "../format.js";
import {accountUrl, chatUrl} from "../router.js";
import {remind} from "../components/actions.js";
import {dialog} from "../components/dialog.js";

export const findInvoice = (detail, id) => id ? detail.invoices.find(i => [i.number, i.invoice_id].includes(id)) : null;

const agingLabel = invoice => invoice.aging_bucket === "paid" ? "Settled"
  : `${String(invoice.aging_bucket ?? "").replace("-", "–")} days`;

export function invoices(detail, route, context) {
  const {customer: c} = detail;
  const body = el("div");
  const status = el("p", {class: "small muted", role: "status"});
  const filter = el("select", {"aria-label": "Invoice filter", onchange: renderRows},
    el("option", {value: "open"}, "Open invoices"), el("option", {value: "all"}, "All invoices"),
    el("option", {value: "overdue"}, "Overdue only"));
  filter.value = context.filter ?? (findInvoice(detail, route.invoice)?.effective_outstanding_cents === 0 ? "all" : "open");
  function renderRows() {
    context.setFilter(filter.value);
    const visible = detail.invoices.filter(i => filter.value === "all" ||
      (filter.value === "open" ? i.effective_outstanding_cents > 0 : i.effective_is_overdue))
      .sort((a, b) => a.due_date.localeCompare(b.due_date));
    body.replaceChildren(visible.length ? table(["Invoice", "Due date", "Aging", "Outstanding"], visible.map(i => {
      const [statusText, tone] = invoiceStatus({days_past_due: 0, ...i});
      const href = accountUrl(c.customer_id, "invoices", i.number);
      return [
        [link(i.number, href, {class: "invoice-link mono"}), i.has_refund && el("span", {class: "chip warning"}, "Refund"),
          i.has_chargeback && el("span", {class: "chip bad"}, "Chargeback")],
        el("time", {datetime: i.due_date}, i.due_date), el("span", {class: `chip ${tone}`.trim()}, statusText),
        money(i.effective_outstanding_cents, c.currency),
      ];
    }), [3]) : empty(filter.value === "all" ? "No invoices recorded." : "No matching invoices. Try All invoices."));
    status.textContent = `${count(visible.length, "invoice")} shown`;
    for (const row of body.querySelectorAll("tbody tr")) {
      row.classList.add("clickable");
      row.addEventListener("click", event => {
        if (!event.target.closest("a") && !event.metaKey && !event.ctrlKey) row.querySelector("a").click();
      });
    }
  }
  renderRows();
  return page("Invoices", "Select an invoice to inspect the balance and available actions.",
    el("div", {class: "row spread"}, el("div", {class: "row"}, filter), status), body);
}

export function showInvoice(detail, route, context) {
  if (!route.invoice) return;
  const c = detail.customer;
  const invoice = findInvoice(detail, route.invoice);
  const box = dialog(invoice?.number ?? "Invoice not found", {side: "right", onClose: context.onInvoiceClose});
  box.node.setAttribute("data-invoice", invoice?.number ?? "");
  if (!invoice) box.content.append(empty("This invoice is not available on the selected account."));
  else {
    const oltp = detail.oltp ?? {};
    const contact = (detail.contacts ?? []).find(item => item.email_valid);
    const block = (oltp.runtime_state ?? {}).churned ? "Account is churned." :
      !invoice.effective_outstanding_cents ? "Invoice is settled." :
        !contact ? "No valid email contact." :
          Number((oltp.budget ?? {}).remaining_cents ?? 0) < 1 ? "Insufficient weekly budget." : null;
    const [status, tone] = invoiceStatus({...invoice, days_past_due: Number(invoice.days_past_due) || 0});
    box.content.append(
      el("div", {class: "row spread"},
        el("p", {class: "label"}, c.name),
        el("span", {class: `chip ${tone}`.trim()}, status)),
      el("p", {class: "mono"}, money(invoice.effective_outstanding_cents, c.currency)),
      fields([["Invoice", invoice.number], ["Issued", invoice.issue_date], ["Due", invoice.due_date],
        ["Aging", agingLabel(invoice)],
        ["Days past due", Number(invoice.days_past_due) > 0 ? `${invoice.days_past_due} days` : "—"],
        ["Outstanding", money(invoice.effective_outstanding_cents, c.currency)],
        ["Refund", invoice.has_refund ? "Yes" : "No"], ["Chargeback", invoice.has_chargeback ? "Yes" : "No"]]),
      el("div", {class: "row"}, link("Discuss invoice", chatUrl(c.customer_id, null, invoice.number, "invoices"), {class: "button primary"}),
        button(`Send reminder · ${money(1, c.currency)}`, () => remind(context.actions, detail, invoice, contact), {disabled: Boolean(block)})),
      ...(block ? [empty(block)] : []));
  }
  box.show();
}
