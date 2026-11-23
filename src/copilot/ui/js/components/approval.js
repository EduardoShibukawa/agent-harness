import {button, el, empty} from "../dom.js";
import {localTime, money} from "../format.js";

// The collector's decision; what happened next is in the answer and the activity tab.
const labels = {consumed: "Approved", rejected: "Rejected", superseded: "Superseded"};
export const approvalStateLabels = {
  open: "Open",
  executing: "Executing",
  failed: "Failed",
  ...labels,
};
export const approvalStateTones = {
  open: "warning",
  executing: "warning",
  failed: "bad",
  consumed: "good",
  rejected: "bad",
  superseded: "",
};

// Routes that reach the customer: each one is a manual touch, and a sent message cannot be recalled.
const TOUCH_ROUTES = new Set(["email", "sms", "scheduled_sms", "call"]);

export function touchNote(pending, manualTouchesThisWeek) {
  if (!TOUCH_ROUTES.has(pending.params?.route)) return null;
  // A scheduled send counts in the week it goes out (server-computed), not the week it was drafted.
  const week = pending.params?.touch_week;
  const other = week && !week.current;
  // The server's count for the send week includes messages already queued before it (JUDGE-A-26).
  const used = Number(week ? week.manual_touches : manualTouchesThisWeek) || 0;
  const when = other ? `the week of ${week.week_start}` : "this week";
  const count = used < 2 ? `manual touch ${used + 1}/2 ${when}` : `manual touch ${used + 1} ${when} (limit 2)`;
  return `Counts as ${count} · cannot be undone once sent`;
}

export function approvalCard(pending, detail, conversation, send, busy) {
  if (!pending?.approval_id) return null;
  const state = pending.state ?? (pending.status && pending.status !== "issued" ? pending.status : "open");
  const isExecuting = state === "executing";
  const isFailed = state === "failed";
  const actionable = state === "open" || isFailed || isExecuting;
  const blocked = Boolean(busy) || isExecuting;
  const budgetBlocked = Number(pending.cost_cents) > detail.oltp.budget.remaining_cents;
  // Same strong confirmation as the contact actions: this touch will cause a complaint or churn.
  const needsSend = Boolean(pending.requires_typed_confirmation);
  const primaryLabel = isFailed ? "Try again" : isExecuting ? "Executing…" : "Approve & execute";
  const approve = button(primaryLabel, () => {
    if (needsSend && typed.value.trim().toUpperCase() !== "SEND") return;
    // The server checks it too: a complaint- or churn-causing draft runs only on "SEND".
    send(needsSend ? "SEND" : "Approve", pending.approval_id);
  }, {class: "primary", disabled: blocked || budgetBlocked || needsSend});
  const typed = el("input", {placeholder: "SEND", "aria-label": "Type SEND to approve", disabled: blocked, oninput: () => {
    approve.disabled = blocked || budgetBlocked || typed.value.trim().toUpperCase() !== "SEND";
  }});
  const headerLabel = {
    open: "Human approval required",
    executing: "Executing approval…",
    failed: "Execution failed",
    consumed: "Approved",
    rejected: "Rejected",
    superseded: "Superseded",
  }[state] ?? "Human approval required";
  const badgeTone = approvalStateTones[state] ?? "";
  const notes = actionable ? pending.warnings ?? [] : [];
  const touch = actionable ? touchNote(pending, detail.oltp.manual_touches_this_week) : null;
  return el("section", {
    class: `panel approval stack approval-${state}`,
    "aria-label": actionable ? "Pending approval" : `Approval ${approvalStateLabels[state] ?? state}`,
    "data-approval-state": state,
  },
    el("div", {class: "row spread"},
      el("div", {class: "row"},
        el("p", {class: "label"}, headerLabel),
        el("span", {class: `chip ${badgeTone}`.trim()}, approvalStateLabels[state] ?? state)),
      el("div", {class: "stack"},
        el("p", {class: "label"}, "Cost to run"),
        el("strong", {class: "mono"}, money(pending.cost_cents)))),
    el("h2", {}, pending.title),
    empty(detail.customer.name),
    el("p", {}, pending.summary),
    touch && el("p", {class: "small muted"}, touch),
    notes.length > 0 && el("div", {class: "stack"}, notes.map(note => el("p", {class: "warning"}, note))),
    isFailed && pending.last_error &&
      el("div", {class: "feedback stack", role: "alert"},
        el("p", {}, `Last attempt failed: ${pending.last_error}`),
        el("p", {class: "small"}, "Retrying reuses the frozen draft and idempotency key so completed side effects are never duplicated.")),
    actionable && budgetBlocked && el("p", {class: "warning"}, "Insufficient weekly budget to approve."),
    actionable && needsSend && el("p", {class: "bad"}, "This touch will cause a complaint (or churn the customer after a first complaint). Type SEND to approve."),
    actionable && needsSend && typed,
    // One footer for the decision: the hint on the left, the two actions on the right (ARQ-003).
    actionable && el("div", {class: "row spread", "data-ui": "approval-footer"},
      el("p", {class: "small muted"}, needsSend ? "Type SEND to approve." : "Nothing runs until you approve."),
      el("div", {class: "row"},
        button("Reject", () => send("Reject", pending.approval_id), {disabled: blocked}),
        approve)));
}

export function approvalHistory(approvals) {
  const historyLabels = {...labels, failed: "Failed", executing: "Executing"};
  const past = approvals.filter(entry => historyLabels[entry.state] || labels[entry.status]);
  if (!past.length) return null;
  return el("details", {class: "panel"},
    el("summary", {}, `Past approvals (${past.length})`),
    el("ul", {class: "stack"}, past.map(entry => {
      const statusText = historyLabels[entry.state] ?? labels[entry.status] ?? entry.status;
      const errText = entry.state === "failed" && entry.last_error ? ` · ${entry.last_error}` : "";
      return el("li", {class: "event mono small"},
        `${statusText} · ${localTime(entry.created_at_utc)}${entry.title ? ` · ${entry.title}` : ""}${errText}`);
    })));
}
