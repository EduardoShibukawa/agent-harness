import {button, el, empty, errorPanel, link, loading} from "../dom.js";
import {label, localTime, utc} from "../format.js";
import {chatUrl} from "../router.js";
import {dialog} from "./dialog.js";

export function groupByDay(items, now = new Date()) {
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  const format = new Intl.DateTimeFormat(undefined, {dateStyle: "medium"});
  const groups = new Map();
  for (const item of items) {
    const date = new Date(item.last_message_at_utc);
    const title = !Number.isFinite(+date) ? "Unknown date" :
      date.toDateString() === now.toDateString() ? "Today" :
        date.toDateString() === yesterday.toDateString() ? "Yesterday" : format.format(date);
    if (!groups.has(title)) groups.set(title, []);
    groups.get(title).push(item);
  }
  return groups;
}

export function conversationOptions(customer, item, actions, restoreFocus) {
  const path = chatUrl(customer, item.conversation_id, item.invoice_number, item.origin_tab);
  return button("⋯", () => {
    let saving = false;
    const box = dialog("Conversation options", {onClose: restoreFocus});
    const feedback = el("div", {role: "alert"});
    const field = el("input", {required: true, maxlength: 240, value: item.title});
    const save = el("button", {class: "primary", type: "submit"}, "Save title");
    const form = el("form", {class: "stack", hidden: true, onsubmit: event => {
      event.preventDefault();
      const title = field.value.trim();
      if (!title || [...title].length > 120 || /\p{Cc}/u.test(field.value)) {
        feedback.textContent = "Enter 1–120 characters without control characters.";
        field.focus();
        return;
      }
      void update({title});
    }}, el("label", {class: "stack"}, "Conversation title", field), save);
    const rename = button("Rename", () => {
      form.hidden = false;
      field.focus();
      field.select();
    }, {"aria-expanded": "false"});
    rename.addEventListener("click", () => rename.setAttribute("aria-expanded", "true"));
    const archive = button(item.archived ? "Unarchive" : "Archive", () => update({archived: !item.archived}));
    const copy = button("Copy link", async () => {
      try {
        await navigator.clipboard.writeText(new URL(path, location.origin).href);
        box.node.close();
        actions.announce("Conversation link copied.");
      } catch {
        feedback.textContent = "Could not copy the link.";
      }
    });
    const controls = [rename, archive, copy, save];
    async function update(body) {
      if (saving) return;
      saving = true;
      feedback.textContent = "";
      controls.forEach(control => { control.disabled = true; });
      try {
        await actions.updateMeta(customer, item.conversation_id, body);
        box.node.close();
      } catch (error) {
        feedback.textContent = error.message;
      } finally {
        saving = false;
        controls.forEach(control => { control.disabled = false; });
        if (box.node.open) (body.title !== undefined ? field : archive).focus();
      }
    }
    box.content.append(el("p", {class: "conversation-title"}, item.title),
      el("div", {class: "row"}, rename, archive, copy), form, feedback);
    box.show();
  }, {class: "history-options", "aria-label": `Options for ${item.title}`, "aria-haspopup": "dialog"});
}

// "From Approvals", never the raw tab token (UX-23).
export const originLabel = tab => `From ${label(tab).replace(/^./, first => first.toUpperCase())}`;

function conversationItem(customer, item, active, actions, restoreFocus) {
  return el("div", {class: "history-item", "data-conversation": item.conversation_id},
    link([
      el("strong", {class: "truncate", title: item.title}, item.title),
      el("span", {class: "truncate muted small", title: item.last_message_preview}, item.last_message_preview),
      (item.invoice_number || item.origin_tab) && el("span", {class: "truncate muted small"},
        [item.invoice_number && `Invoice ${item.invoice_number}`, item.origin_tab && originLabel(item.origin_tab)].filter(Boolean).join(" · ")),
      el("div", {class: "row small"},
        el("time", {class: "truncate", datetime: item.last_message_at_utc, title: utc(item.last_message_at_utc)},
          localTime(item.last_message_at_utc))),
      (item.pending_approval || item.archived) && el("div", {class: "row small"},
        item.pending_approval && el("span", {class: "chip warning"}, "Approval pending"),
        item.archived && el("span", {class: "chip"}, "Archived")),
    ], chatUrl(customer, item.conversation_id, item.invoice_number, item.origin_tab), {
      class: "rail-item", "aria-current": active ? "page" : null,
    }), conversationOptions(customer, item, actions, restoreFocus));
}

export function conversationHistory(actions, {rail = false} = {}) {
  const rows = el("div", {class: rail ? "rail-scroll" : "stack"});
  const status = el("p", {class: "history-status small muted", role: "status"});
  const search = el("input", {type: "search", maxlength: 160, placeholder: "Search conversations…",
    autocomplete: "off", enterkeyhint: "search",
    "aria-label": "Search conversations", oninput: () => actions.filter({q: search.value}),
    onkeydown: event => {
      if (event.key === "ArrowDown") { event.preventDefault(); rows.querySelector("a")?.focus(); }
    }});
  const archived = el("input", {type: "checkbox", "aria-label": "Include archived",
    onchange: () => actions.filter({includeArchived: archived.checked})});
  const controls = el("div", {class: "history-controls stack", role: "search"}, search,
    el("label", {class: "row small"}, archived, "Include archived"));
  const render = ({route, history, clock}) => {
    const {items, busy, more, error, appending, q, includeArchived} = history;
    search.disabled = archived.disabled = !route.customer;
    if (search.value !== q) search.value = q;
    archived.checked = includeArchived;
    const active = document.activeElement;
    const currentRow = active?.closest("[data-conversation]");
    const focusRow = currentRow?.parentElement && rows.contains(currentRow) ? currentRow.dataset.conversation : null;
    const focusLoad = rows.contains(active) && active.matches(".history-more, .feedback button");
    const scroll = rows.scrollTop;
    const rowFor = id => rows.querySelector(`[data-conversation="${CSS.escape(id)}"]`);
    const content = !route.customer ? empty("Select an account to view conversations.") :
      !items && busy ? loading("Loading conversations…") : items?.length ?
        [...groupByDay(items, clock ? new Date(clock) : undefined)].map(([day, list]) =>
        el("section", {class: "history-group"}, el(rail ? "h3" : "h2", {class: "label"}, day), list.map(item =>
          conversationItem(route.customer, item, !route.draft && route.conversation === item.conversation_id, actions,
            () => {
              if (rows.isConnected && actions.currentCustomer() === route.customer) {
                (rowFor(item.conversation_id)?.querySelector(".history-options") ?? search).focus();
              }
            })))) : !error && empty(q.trim() ? "No conversations match your search." :
        includeArchived ? "No conversations on this account." : "No active conversations on this account.");
    rows.replaceChildren(...[content].flat().filter(Boolean),
      ...[error && errorPanel(error, () => actions.load(appending)),
        more && !error && button(busy && appending ? "Loading more…" : "Load more", () => actions.load(true),
          {class: "history-more", "aria-disabled": busy ? "true" : null})].filter(Boolean));
    rows.scrollTop = scroll;
    status.textContent = route.customer && items && !error ?
      busy ? (appending ? "Loading more conversations…" : "Refreshing conversations…") :
        `${items.length} conversation${items.length === 1 ? "" : "s"} shown` : "";
    if (focusRow) (rowFor(focusRow)?.querySelector(active.matches("a") ? "a" : "button") ?? search).focus({preventScroll: true});
    else if (focusLoad) (rows.querySelector(".history-more, .feedback button") ??
      [...rows.querySelectorAll("a")].at(-1) ?? search).focus({preventScroll: true});
  };
  return {controls, rows, status, render};
}
