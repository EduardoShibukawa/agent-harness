import {request} from "../api.js";
import {button, el, errorPanel} from "../dom.js";
import {localTime, money, outcomeLabel} from "../format.js";
import {dialog} from "./dialog.js";

export function actionsController(refresh, announce) {
  let busy = false;
  async function perform(task, text, box) {
    if (busy) return;
    busy = true;
    const controls = [...(box?.node.querySelectorAll("button, input, select") ?? [])];
    const enabled = controls.filter(node => !node.disabled);
    enabled.forEach(node => { node.disabled = true; });
    box?.node.setAttribute("aria-busy", "true");
    let result;
    let failed = false;
    const openDrawer = document.querySelector("dialog[open].drawer:not(.left)");
    try {
      result = await task();
      if (box?.node.open) {
        box.node.close();
        if (openDrawer?.open) openDrawer.close();
      }
      announce(typeof text === "function" ? text(result) : text);
    } catch (error) {
      failed = true;
      if (box?.node.open) {
        box.content.prepend(errorPanel(new Error(`${error.message} Check Activity or System before trying this action again.`)));
        box.node.addEventListener("close", () => {
          if (openDrawer?.open) openDrawer.close();
          void refresh({keepDialog: true});
        }, {once: true});
      } else announce(error.message);
    } finally {
      busy = false;
      // A response can be lost after a write commits. Don't replay the same action
      // from stale controls; close and review freshly loaded workspace data.
      enabled.forEach(node => { node.disabled = failed && !node.hasAttribute("autofocus"); });
      box?.node.removeAttribute("aria-busy");
      // Even a partially failed operation can affect activity or the budget.
      if (!failed || !box?.node.open) await refresh({keepDialog: true});
    }
    return result;
  }
  function mutate(success, path, body, method = "POST", box) {
    return perform(() => request(path, {method, body}), success, box);
  }
  function confirm(detail, {title, cost, touch, sendAt, run, success}) {
    if (detail.oltp.runtime_state.churned) return announce("Blocked: account is churned.");
    // The same rule AltPay applies inside the send (ARCH-24): the week the touch goes out in,
    // counting messages already queued before it. The server re-checks and refuses (409) anything
    // worse than what is confirmed here.
    const {used, when, level} = touchFatigue(detail.oltp, sendAt);
    const fatigued = touch && level !== "none";
    const box = dialog(title, {wide: true});
    const input = el("input", {placeholder: "SEND", "aria-label": "Type SEND to confirm", oninput: () => {
      submit.disabled = input.value.trim().toUpperCase() !== "SEND";
    }});
    const submit = el("button", {type: "submit", class: "primary", disabled: fatigued}, "Confirm action");
    box.content.append(el("form", {class: "stack", onsubmit: event => {
      event.preventDefault();
      if (fatigued && input.value.trim().toUpperCase() !== "SEND") return;
      perform(() => run(touch ? level : undefined), success, box);
    }}, el("p", {}, `${detail.customer.name} · ${cost}`),
    touch && el("p", {}, `Manual touches ${when}: ${used}/2.`),
    fatigued && el("p", {class: "bad"}, level === "churn"
      ? "This touch causes a second complaint and churns the account. Type SEND to proceed."
      : "This touch causes a complaint; a second complaint churns the account. Type SEND to proceed."),
    fatigued && input, el("div", {class: "row", "data-ui": "action-grid"}, submit, button("Cancel", () => box.node.close()))));
    box.show();
  }
  return {confirm, mutate};
}

const weekStart = iso => {
  const day = new Date(`${iso.slice(0, 10)}T00:00:00Z`);
  day.setUTCDate(day.getUTCDate() - ((day.getUTCDay() + 6) % 7));
  return day.toISOString().slice(0, 10);
};
const MANUAL = new Set(["email", "sms", "outbound_call"]);

// Manual touches already in the week a touch goes out (now, or `sendAt`), plus messages queued to go
// out before it, and the certain outcome of one more: 3rd touch -> complaint, 2nd complaint -> churn.
export function touchFatigue(oltp, sendAt) {
  const at = sendAt ?? oltp.current_utc;
  const week = weekStart(at);
  const current = week === (oltp.week_start ?? weekStart(oltp.current_utc));
  const touched = current ? Number(oltp.manual_touches_this_week) || 0 : (oltp.touch_events ?? []).filter(t =>
    t.week_start === week && !Number(t.is_historical) && MANUAL.has(t.mechanism)).length;
  const queued = (oltp.scheduled_messages ?? []).filter(m =>
    m.status === "pending" && weekStart(m.send_at_utc) === week && m.send_at_utc <= at).length;
  const used = touched + queued;
  const complaints = Number(oltp.runtime_state?.complaints_count) || 0;
  const level = used < 2 ? "none" : complaints >= 1 ? "churn" : "complaint";
  return {used, level, when: current ? "this week" : `the week of ${week}`};
}

export function remind(actions, detail, invoice, contact) {
  const customer_id = detail.customer.customer_id;
  const invoice_ids = [invoice.invoice_id];
  const amount_cents = invoice.effective_outstanding_cents;
  actions.confirm(detail, {
    title: `Email a payment link for ${invoice.number} to ${contact.name}`, cost: money(1), touch: true,
    // Link + email in one AltPay transaction: a refused email creates no link (ARCH-20).
    run: async confirm_fatigue => (await request("/altpay/payment-link-deliveries", {method: "POST", body: {
      customer_id, invoice_ids, amount_cents, channel: "email", contact_id: contact.contact_id,
      subject: `Payment Reminder (${money(amount_cents, detail.customer.currency)})`,
      body: "Please pay securely via {payment_link_url}", confirm_fatigue,
    }})).delivery,
    success: result => `Email ${result.touch.status} · ${outcomeLabel(result.touch.outcome)}. See Activity for details.`,
  });
}

export function outreach(actions, detail, contact, channel) {
  const common = {customer_id: detail.customer.customer_id, contact_id: contact.contact_id};
  const sms = "Friendly reminder from Quellbrook IT Services regarding your open balance.";
  const channels = {
    email: ["Send email", money(1), "emails", {...common, subject: "Account Follow-up",
      body: "Following up on your open Quellbrook invoice balance."}],
    sms: ["Send SMS", money(5), "sms", {...common, body: sms}],
    schedule: [`Schedule SMS for ${localTime(contact.next_sms_window_utc, contact.timezone)} (their time)`,
      `${money(5)} at send time`, "scheduled-messages",
      {...common, channel: "sms", body: sms, send_at_utc: contact.next_sms_window_utc}],
    call: ["Place outbound call", money(200), "calls", {...common, script: "Collections follow-up"}],
    autopay: ["Record Auto-Pay offer (deliver by message or call)", money(0), "autopay-offers", common],
  };
  const [title, cost, path, body] = channels[channel];
  actions.confirm(detail, {title: `${title} · ${contact.name}`, cost, touch: channel !== "autopay",
    sendAt: body.send_at_utc,
    run: confirm_fatigue => request(`/altpay/${path}`, {method: "POST", body: {...body, confirm_fatigue}}),
    success: result => result.touch ? `${result.touch.status} · ${outcomeLabel(result.touch.outcome)}. See Activity for details.`
      : `${channel === "schedule" ? "SMS scheduled" : "Auto-Pay offer recorded"}. See Activity for details.`});
}
