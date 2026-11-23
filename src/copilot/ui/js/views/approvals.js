import {approvalsPath, request} from "../api.js";
import {button, el, errorPanel, link, loading, page} from "../dom.js";
import {localTime, money} from "../format.js";
import {chatUrl} from "../router.js";
import {approvalStateLabels, approvalStateTones} from "../components/approval.js";

export function mergeActionableApprovals(openList = [], failedList = []) {
  const seen = new Set();
  const combined = [];
  for (const item of [...failedList, ...openList]) {
    if (!item?.approval_id || seen.has(item.approval_id)) continue;
    seen.add(item.approval_id);
    combined.push(item);
  }
  return combined.sort((a, b) => String(b.created_at_utc ?? "").localeCompare(String(a.created_at_utc ?? "")));
}

// Two open drafts for the same invoice would let a collector approve one and leave a stale twin.
const draftKey = item => `${item.invoice_number ?? ""}\u0000${item.title ?? ""}`;
export function duplicateOpenDraftIds(items = []) {
  const counts = new Map();
  const open = items.filter(item => (item.state ?? "open") === "open");
  for (const item of open) counts.set(draftKey(item), (counts.get(draftKey(item)) ?? 0) + 1);
  return new Set(open.filter(item => counts.get(draftKey(item)) > 1).map(item => item.approval_id).filter(Boolean));
}

export function approvalInboxRow(customer, item, duplicate = false) {
  const state = item.state ?? "open";
  const tone = approvalStateTones[state] ?? "";
  const stateText = approvalStateLabels[state] ?? state;
  const threadTitle = item.conversation_title || "Conversation";
  const actionText = state === "failed" ? "Open & retry" : state === "open" ? "Review in conversation" : "Open conversation";
  const cost = item.cost_cents == null ? item.cost_label ?? null : money(item.cost_cents);
  return el("article", {
    class: `panel approval stack approval-${state}`,
    role: "listitem",
    "data-approval-state": state,
  },
    el("div", {class: "row spread"},
      el("div", {class: "row"},
        el("span", {class: `chip ${tone}`.trim()}, stateText),
        item.attempt_count > 0 && el("span", {class: "small muted"},
          `${item.attempt_count} attempt${item.attempt_count === 1 ? "" : "s"}`)),
      cost && el("strong", {class: "mono"}, cost)),
    el("h2", {}, item.title),
    el("p", {}, item.summary),
    duplicate && el("p", {class: "small warning", role: "note"}, "Another open draft for this invoice is already pending."),
    item.last_error && el("div", {class: "feedback stack", role: "alert"},
      el("p", {}, `Last attempt failed: ${item.last_error}`)),
    el("div", {"data-ui": "approval-footer", class: "row spread"},
      el("div", {class: "row small muted"},
        el("strong", {}, threadTitle),
        item.invoice_number && el("span", {}, `Invoice ${item.invoice_number}`),
        item.created_at_utc && el("time", {datetime: item.created_at_utc}, localTime(item.created_at_utc))),
      link(actionText, chatUrl(customer, item.conversation_id, item.invoice_number, item.origin_tab), {
        class: `button${state === "open" || state === "failed" ? " primary" : ""}`,
        "aria-label": `${actionText} for ${item.title} in ${threadTitle}`,
      })));
}

export function approvals(detail, _route, context = {}) {
  const customer = detail.customer.customer_id;
  const list = el("div", {class: "stack", role: "list", "aria-label": "Approval drafts"});
  const status = el("p", {class: "small muted", role: "status"});
  const filter = el("select", {"aria-label": "Filter approvals", onchange: () => void load()},
    el("option", {value: "actionable"}, "Open & failed"),
    el("option", {value: "open"}, "Open only"),
    el("option", {value: "failed"}, "Failed only"),
    el("option", {value: "recent"}, "All recent"));
  const refreshBtn = button("Refresh", () => void load(), {"aria-label": "Refresh approvals"});
  let busy = false;

  async function load() {
    if (busy) return;
    busy = true;
    filter.disabled = true;
    refreshBtn.disabled = true;
    status.textContent = "";
    list.replaceChildren(loading("Loading approval inbox…"));
    try {
      let items;
      if (filter.value === "actionable") {
        const [openRes, failedRes] = await Promise.all([
          request(approvalsPath(customer, {state: "open"}), {signal: context.signal}),
          request(approvalsPath(customer, {state: "failed"}), {signal: context.signal}),
        ]);
        items = mergeActionableApprovals(openRes.approvals, failedRes.approvals);
      } else {
        const res = await request(approvalsPath(customer, {state: filter.value}), {signal: context.signal});
        items = res.approvals ?? [];
      }
      if (context.isCurrent && !context.isCurrent()) return;
      if (!items.length) {
        const emptyMsg = {
          actionable: "No open or failed approvals for this account.",
          open: "No open approvals waiting for review on this account.",
          failed: "No failed approvals on this account.",
          recent: "No approval drafts recorded for this account.",
        }[filter.value] ?? "No approvals found.";
        list.replaceChildren(el("article", {class: "panel stack", role: "listitem"},
          el("h2", {}, "Nothing waiting for review"),
          el("p", {class: "muted"}, emptyMsg),
          el("p", {class: "small muted"},
            "A draft appears here as soon as the copilot prepares one in a conversation for this account.")));
        status.textContent = "0 approvals shown";
      } else {
        const duplicates = duplicateOpenDraftIds(items);
        list.replaceChildren(...items.map(item => approvalInboxRow(customer, item, duplicates.has(item.approval_id))));
        status.textContent = `${items.length} approval${items.length === 1 ? "" : "s"} shown`;
      }
    } catch (error) {
      if (error.name === "AbortError") return;
      if (context.isCurrent && !context.isCurrent()) return;
      list.replaceChildren(errorPanel(error, () => void load()));
      status.textContent = "";
    } finally {
      busy = false;
      filter.disabled = false;
      refreshBtn.disabled = false;
    }
  }

  void load();
  return page("Approvals", "Review open and failed approval drafts across conversations for this account.",
    el("div", {class: "row spread"}, el("div", {class: "row"}, filter, refreshBtn), status),
    list);
}
