import {button, el, empty, fields, page, panel} from "../dom.js";
import {label, localTime, money} from "../format.js";
import {outreach} from "../components/actions.js";
import {dialog} from "../components/dialog.js";

const windowLabel = (open, nextUtc, timeZone) => open ? "Open"
  : nextUtc ? `Next: ${localTime(nextUtc, timeZone)} (their time)` : "Unavailable";

export function contacts(detail, actions) {
  const oltp = detail.oltp ?? {};
  const state = oltp.runtime_state ?? {};
  const used = Number(oltp.manual_touches_this_week) || 0;
  const list = Array.isArray(detail.contacts) ? detail.contacts : [];
  return page("Contacts", "Review consent, delivery status and contact windows before reaching out.",
    state.churned ? el("p", {class: "feedback"}, "Outreach is locked: this account has churned.")
      : used >= 2 ? el("p", {class: "feedback"}, `Weekly manual touches: ${used}/2. Another manual touch triggers a complaint.`) : null,
    list.length ? el("div", {class: "grid"}, list.map(contact => panel(
      el("div", {class: "row spread"}, el("h2", {}, contact.name), el("span", {class: "chip"}, label(contact.role))),
      el("div", {class: "stack"},
        el("p", {class: "small muted"}, contact.email ?? "No email on file"),
        el("p", {class: "small muted"}, contact.phone ?? "No phone on file")),
      el("div", {class: "row"},
        el("span", {class: `chip${contact.email_valid ? " good" : " warning"}`},
          contact.email_valid ? "Email valid" : "Email unavailable"),
        el("span", {class: `chip${contact.sms_effective_consent ? " good" : ""}`},
          contact.sms_effective_consent ? "SMS consent" : "No SMS consent"),
        contact.timezone && el("span", {class: "small muted"}, `${contact.local_time_label} · ${contact.timezone}`)),
      el("div", {}, button("Review contact", () => showContact(detail, contact, actions))))))
      : empty("No contacts on this account."));
}

function showContact(detail, contact, actions) {
  const {runtime_state: state = {}, budget = {}} = detail.oltp ?? {};
  const moneyLeft = Number(budget.remaining_cents ?? 0);
  const currency = detail.customer.currency;
  const smsNow = contact.sms_available_now;
  const box = dialog(contact.name, {side: "right"});
  const action = (text, channel, blocked) => button(text, () => outreach(actions, detail, contact, channel),
    {disabled: Boolean(state.churned || blocked)});
  box.content.append(
    el("div", {class: "row spread"},
      el("p", {class: "label"}, label(contact.role)),
      el("span", {class: `chip${contact.email_valid ? " good" : " warning"}`},
        contact.email_valid ? "Email valid" : "Email unavailable")),
    fields([
      ["Email", contact.email ?? "Not on file"],
      ["Email status", contact.email_valid ? "Valid" : contact.email_bounced_at ? `Bounced ${localTime(contact.email_bounced_at)}` : "Unavailable"],
      ["Phone", contact.phone ?? "Not on file"],
      ["SMS consent", state.opted_out_sms ? "Account opted out"
        : contact.sms_effective_consent ? "On file" : "No SMS consent on file"],
      ["Local time", contact.timezone ? `${contact.local_time_label} · ${contact.timezone}` : contact.local_time_label],
      ["SMS window", windowLabel(smsNow, contact.next_sms_window_utc, contact.timezone)],
      ["Call window", windowLabel(contact.call_available_now, contact.next_call_window_utc, contact.timezone)],
    ]), el("div", {class: "row"},
      action(`Email · ${money(1, currency)}`, "email", !contact.email_valid || moneyLeft < 1),
      action(`${smsNow ? "SMS" : "Schedule SMS"} · ${money(5, currency)}`, smsNow ? "sms" : "schedule",
        !contact.phone || !contact.sms_effective_consent || moneyLeft < 5 || (!smsNow && !contact.next_sms_window_utc)),
      action(`Call · ${money(200, currency)}`, "call", !contact.phone || !contact.call_available_now || moneyLeft < 200),
      action(state.autopay_enrolled ? "Auto-Pay enrolled" : "Offer Auto-Pay", "autopay", state.autopay_enrolled)),
    state.churned ? empty("Outreach is locked for this account.") : empty(`Weekly outreach budget remaining: ${money(moneyLeft, currency)}`));
  box.show();
}
