import {el, empty, page, panel} from "../dom.js";
import {count, label, localTime, mechanismLabel, money, outcomeLabel, parsedList} from "../format.js";

export function timeline(touches) {
  return touches.length ? el("ul", {class: "stack"}, touches.map(touch => el("li", {class: "event"},
    el("div", {class: "row spread"},
      el("strong", {}, mechanismLabel(touch.mechanism)),
      el("time", {class: "small muted", datetime: touch.occurred_at_utc},
        localTime(touch.occurred_at_utc))),
    el("p", {class: "small muted"}, `${label(touch.status)} · ${outcomeLabel(touch.outcome)} · ${money(touch.cost_cents)}${
      Number(touch.is_historical) ? " · simulated (before the export date)" : ""}`),
    el("p", {}, touch.summary)))) : empty("No outreach activity recorded.");
}

// A payment plan is described by what the customer agreed to, never by its internal identifier.
function planSummary(plan) {
  const instalments = parsedList(plan.instalments_json).length || 1;
  const created = plan.created_at_utc ? ` · offered ${localTime(plan.created_at_utc)}` : "";
  return `${count(instalments, "instalment")} · ${money(plan.total_amount_cents, plan.currency)} · ` +
    `${label(plan.status)}${created}`;
}

// An Auto-Pay offer is described by its state and when it was made, never by its identifier.
function offerSummary(offer) {
  const made = offer.created_at_utc ? ` · offered ${localTime(offer.created_at_utc)}` : "";
  const answered = offer.responded_at_utc ? ` · answered ${localTime(offer.responded_at_utc)}` : "";
  return `Auto-Pay · ${label(offer.status)}${made}${answered}`;
}

export function activity(detail) {
  const oltp = detail.oltp ?? {};
  const touches = Array.isArray(oltp.touch_events) ? oltp.touch_events : [];
  const entries = [
    ["Payment links", oltp.payment_links, link => `${money(link.amount_cents, link.currency)} · ${label(link.status)}` +
      `${link.created_at_utc ? ` · sent ${localTime(link.created_at_utc)}` : ""}`],
    ["Payment plans", oltp.payment_plans, planSummary],
    ["Scheduled messages", oltp.scheduled_messages, item => `${mechanismLabel(item.channel)} · ${localTime(item.send_at_utc)} · ${
      item.status === "held_fatigue" ? "held, not sent: it would now cause a complaint nobody confirmed" : label(item.status)}`],
    ["Auto-Pay offers", oltp.autopay_offers, offerSummary],
  ].map(([title, list, describe]) => [title, Array.isArray(list) ? list : [], describe])
    // A section with nothing to audit stays out of the page: the touch history above already explains it.
    .filter(([, items]) => items.length);
  return page("Activity", "Audit outreach and payment arrangements.",
    panel(el("div", {class: "row spread"},
      el("h2", {}, "Touch history"),
      el("span", {class: "small muted"}, count(touches.length, "touch", "touches"))),
      timeline([...touches].reverse())),
    entries.length ? el("div", {class: "grid"}, entries.map(([title, items, describe]) => panel(
      el("div", {class: "row spread"},
        el("h2", {}, title),
        el("span", {class: "small muted"}, count(items.length, "entry", "entries"))),
      el("ul", {class: "stack"}, items.map(item => el("li", {class: "event"}, describe(item)))))))
      : empty("No payment links, plans, scheduled messages or Auto-Pay offers recorded for this account."));
}
