import {historyPath, request, requestId} from "../api.js";
import {button, el, empty, errorPanel, link, loading} from "../dom.js";
import {label, localTime, money, parsedList, utc} from "../format.js";
import {accountUrl, chatUrl, recentUrl} from "../router.js";
import {approvalCard, approvalHistory} from "../components/approval.js";
import {blockByType, blocksByType, legacyBlockDocument, renderBlock, suggestionItems} from "../components/blocks.js";
import {conversationOptions} from "../components/history.js";
import {markdown} from "../components/markdown.js";
import {findInvoice} from "./invoices.js";

const prompts = [
  "Which overdue invoice is oldest?",
  "Show the balance and aging breakdown.",
  "What are the outreach policy and budget rules?",
];
const blank = {messages: [], approvals: [], pending_approval: null, approval: null};

export function mergeHistory(snapshot, latest) {
  const first = latest.messages[0]?.message_id;
  if (first == null || !snapshot?.messages.some(item => item.message_id === first)) return latest;
  return {...latest, has_more_before: snapshot.has_more_before,
    messages: [...snapshot.messages.filter(item => item.message_id < first), ...latest.messages]};
}

// The latest answer's suggestions as buttons: each sends its canonical phrase (routes deterministically server-side).
export function suggestionButtons(doc, onSuggest, disabled = false) {
  const block = blockByType(doc, "suggestions");
  const items = block ? suggestionItems(block.payload) : [];
  if (!items.length || typeof onSuggest !== "function") return null;
  return el("div", {class: "row suggestions", role: "group", "aria-label": "Suggested next messages",
    "data-block-type": "suggestions"},
    items.map(item => button(item.label, () => onSuggest(item.message), {
      disabled, title: item.message, "data-suggestion": item.message})));
}

export function message(item, currentApproval, onSuggest, busy = false) {
  const assistant = item.role === "assistant";
  const role = assistant ? "assistant" : "user";
  // The "Q" badge marks the assistant's turn beside its label (ARQ-003 focused conversation).
  const speaker = el("div", {class: "row"},
    assistant && el("span", {"data-ui": "assistant-badge", "aria-hidden": "true"}, "Q"),
    el("strong", {}, assistant ? "Copilot" : "You"));
  const header = el("div", {class: "row spread"}, speaker,
    item.created_at_utc && el("time", {class: "small muted", datetime: item.created_at_utc, title: utc(item.created_at_utc)},
      localTime(item.created_at_utc)));
  if (!assistant) {
    return el("article", {class: "message panel stack user", "data-role": role, "data-message-id": item.message_id,
      tabindex: "-1"}, header, el("p", {class: "markdown"}, item.content));
  }
  // The server projects old chart_snapshot/action turns into blocks at read time. The local helper
  // only covers a stale browser snapshot; it is never a second source of truth.
  const doc = item.schema === "blocks/1" && Array.isArray(item.blocks)
    ? {schema: item.schema, blocks: item.blocks} : legacyBlockDocument(item);
  const actions = parsedList(item.actions_json);
  const result = actions.filter(action => !["pending_approval", "chart_snapshot", "turn_receipt"].includes(action.tool));
  const draft = blockByType(doc, "approval")?.payload ??
    actions.find(action => action.tool === "pending_approval")?.pending_approval;
  const textBlock = blockByType(doc, "text");
  const answer = textBlock ? renderBlock(textBlock) : markdown(item.content);
  const receipt = blockByType(doc, "receipt");
  // Every block renders through the registry. text/chart/receipt/approval keep their special
  // placement; table, kpi and any unknown type/version render in document order so an unknown
  // block degrades to labelled text instead of silently disappearing (SPEC-004/005, ARQ-003).
  const handled = new Set(["text", "chart", "receipt", "approval", "suggestions"]);
  const extraBlocks = (doc.blocks ?? []).filter(block => block?.type && !handled.has(block.type)).map(renderBlock);
  return el("article", {class: "message panel stack", "data-role": role, "data-message-id": item.message_id,
    tabindex: "-1"},
    header,
    draft && draft.approval_id !== currentApproval
      ? el("details", {}, el("summary", {}, `Past draft · ${draft.title}`), answer) : answer,
    blocksByType(doc, "chart").map(renderBlock),
    extraBlocks,
    onSuggest ? suggestionButtons(doc, onSuggest, busy)
      : blockByType(doc, "suggestions") && renderBlock(blockByType(doc, "suggestions")),
    result.length > 0 && el("p", {class: "good small"}, `Recorded: ${result.map(action => label(action.tool)).join(" · ")}`),
    receipt ? renderBlock(receipt) : el("p", {class: "mono small muted"},
      `${money(item.model_cost_cents ?? 0)} model cost · ${item.elapsed_ms ?? 0} ms`));
}

// A turn that carried a draft (blocks/1 approval block, or a legacy pending_approval action).
const hasDraft = item => (Array.isArray(item.blocks) && item.blocks.some(block => block?.type === "approval"))
  || parsedList(item.actions_json).some(action => action.tool === "pending_approval");

// A turn is identified by who said what, so the optimistic copy and the stored one are the same turn.
export const turnKeys = messages => messages.map(item => `${item.role}\u0000${item.content}`);
export const sameStart = (shown, keys) => shown.length <= keys.length && shown.every((key, index) => key === keys[index]);

export function conversationHeader(detail, route, menu) {
  const c = detail.customer;
  const inv = findInvoice(detail, route.invoice);
  return [menu, link(
    [el("span", {class: "wide-only"}, "← Back to account"), el("span", {class: "mobile-label"}, "←")],
    accountUrl(c.customer_id, route.tab, route.invoice), {class: "button", "aria-label": "Back to account"}),
    el("div", {class: "bar-identity"},
      el("h1", {class: "truncate", title: c.name}, c.name),
      inv && el("span", {class: "chip mono"}, `Invoice ${inv.number}`)),
    link("New chat", chatUrl(c.customer_id, null, inv?.number, route.tab), {class: "button", "aria-label": "New conversation"})];
}

export function conversation(detail, route, context) {
  const customer = detail.customer.customer_id;
  const isNew = route.draft;
  const invoice = findInvoice(detail, route.invoice);
  const suffix = invoice ? `\n\nSelected invoice: ${invoice.number}` : "";
  const maxLength = 4000 - suffix.length;
  // Only the turns are a live log, and new turns are appended: a screen reader hears each new
  // message once, never the whole transcript again (UX-09). Headings, cards and errors sit outside it.
  const log = el("div", {class: "chat-scroll"});
  const turns = el("div", {class: "transcript", role: "log", "aria-live": "polite", "aria-label": "Conversation transcript"});
  const top = el("div", {class: "stack"});
  const bottom = el("div", {class: "stack"});
  const stream = el("div", {class: "chat-column stack"}, top, turns, bottom);
  let shownKeys = [];
  let shownApproval;
  const status = el("div", {"aria-live": "polite"});
  const heading = el("header", {class: "chat-column conversation-heading"});
  const archiveNote = el("p", {class: "small muted", hidden: true}, "Archived conversation. Sending a new message will reopen it.");
  const earlier = el("div", {class: "stack", hidden: true});
  const loadEarlierButton = button("Load earlier messages", loadEarlier);
  const earlierStatus = el("div", {role: "status", class: "small muted"});
  earlier.append(loadEarlierButton, earlierStatus);
  const input = el("textarea", {
    "aria-label": "Message Copilot", rows: 2, maxlength: maxLength, placeholder: "Ask Copilot about this account…",
    oninput: updateDraft, onkeydown: event => {
      if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
        event.preventDefault();
        if (!submit.disabled) form.requestSubmit();
      }
    },
  });
  input.value = (context.draft() ?? "").slice(0, maxLength);
  const submit = el("button", {type: "submit", class: "primary"}, "Send message");
  const form = el("form", {class: "composer", onsubmit: event => {
    event.preventDefault();
    if (!submit.disabled && input.value.trim()) void send(input.value.trim());
  }}, el("div", {class: "chat-column stack"},
    status, archiveNote,
    // The focused topic and the send shortcut sit in the composer's meta row, never in #topbar/#tabs.
    el("div", {class: "row spread small muted", "data-ui": "composer-meta"},
      el("div", {class: "row"},
        invoice && el("span", {class: "chip mono"}, `Invoice ${invoice.number}`),
        invoice && link("Clear", chatUrl(customer, isNew ? null : route.conversation, null, route.tab),
          {class: "small", "aria-label": `Remove invoice ${invoice.number} from this message`})),
      el("span", {class: "small"}, "Enter sends · Shift+Enter newline")),
    route.invoice && !invoice && empty("Selected invoice not found on this account; no invoice context will be sent."),
    el("div", {class: "row"}, input, submit)));
  log.append(stream);

  let snapshot = isNew ? blank : context.initialHistory?.snapshot ?? null;
  let loadingHistory = !isNew && !context.initialHistory;
  let loadingEarlier = false;
  let busy = false;
  let executingApprovalId = null;
  let historyError = context.initialHistory?.error;
  let lastError;
  // The failed turn, kept with its ids so "Retry" resends the same request: the server returns the
  // stored answer if it already ran, so nothing is sent or charged twice.
  let retryTurn;
  const newTurnId = () => requestId().replace(/[^A-Za-z0-9]/g, "");

  // Instant echo: the user's message and a "Thinking…" pill land before POST /chat resolves, and the
  // stored turn replaces them. `status` already announces the wait, so the copies are aria-hidden.
  let pendingTurns = [];
  const clearPending = () => {
    pendingTurns.forEach(node => node.remove());
    pendingTurns = [];
  };
  function echoTurn(text) {
    clearPending();
    const pill = el("article", {class: "message panel stack", "data-role": "assistant", "data-ui": "typing-pill",
      "aria-hidden": "true"},
      el("div", {class: "row"}, el("span", {"data-ui": "assistant-badge", "aria-hidden": "true"}, "Q"),
        el("strong", {}, "Copilot")), el("p", {class: "small muted"}, "Thinking…"));
    pendingTurns = [
      el("article", {class: "message panel stack user", "data-role": "user", "data-ui": "optimistic",
        "aria-hidden": "true"},
        el("div", {class: "row spread"}, el("strong", {}, "You")), el("p", {class: "markdown"}, text)),
      pill,
    ];
    turns.append(...pendingTurns);
    log.scrollTop = log.scrollHeight;
  }

  function currentApproval() {
    const base = snapshot?.approval ?? snapshot?.pending_approval;
    if (!base) return null;
    if (executingApprovalId && base.approval_id === executingApprovalId) {
      return {...base, state: "executing"};
    }
    return base;
  }

  function updateDraft() {
    context.saveDraft(input.value);
    syncControls();
  }

  function syncControls() {
    input.readOnly = busy || !snapshot || Boolean(historyError);
    submit.disabled = input.readOnly || !input.value.trim();
  }

  function renderHeading() {
    const title = isNew ? "New conversation" : snapshot?.title ?? "Conversation";
    archiveNote.hidden = !snapshot?.archived;
    heading.replaceChildren(...[
      el("h2", {class: "conversation-title"}, title),
      snapshot?.archived && el("span", {class: "chip"}, "Archived"),
      !isNew && snapshot && conversationOptions(route.customer, snapshot, context.historyActions, () => {
        if (context.isCurrent()) heading.querySelector("button")?.focus();
      }),
    ].filter(Boolean));
  }

  function render(scroll = false) {
    renderHeading();
    clearPending();  // the stored turn (or the failure panel) replaces the optimistic echo
    earlier.hidden = !snapshot?.has_more_before;
    loadEarlierButton.disabled = busy || loadingEarlier;
    const activeApproval = currentApproval();
    const activeDraftId = snapshot?.pending_approval?.approval_id ??
      (["open", "failed", "executing"].includes(activeApproval?.state) ? activeApproval?.approval_id : null);
    const failed = lastError && el("div", {class: "feedback stack", role: "alert"},
      el("p", {}, lastError.message),
      retryTurn && el("p", {}, "Retrying is safe: if the server already answered, you get that answer and nothing runs or is charged twice."),
      retryTurn && button("Retry last message", () => send(retryTurn.text, retryTurn.approvalId, retryTurn), {disabled: busy || Boolean(historyError)}),
      isNew && retryTurn && link("Check conversation history", recentUrl(customer)));
    top.replaceChildren(earlier,
      ...(!snapshot ? [loadingHistory ? loading("Loading server history…") :
        errorPanel(historyError, () => loadHistory())]
        : !snapshot.messages.length ? [el("section", {class: "panel stack"},
          el("h2", {}, "What would you like to know?"),
          empty("Review balances, check policy, or ask Copilot to prepare an action for your approval."),
          el("div", {class: "row"}, prompts.map(prompt => button(prompt, () => {
            input.value = prompt; updateDraft(); input.focus();
          }, {disabled: busy}))))] : []));
    renderTurns(snapshot?.messages ?? [], activeDraftId);
    bottom.replaceChildren(...[
      snapshot && historyError && errorPanel(historyError, () => loadHistory()),
      snapshot && approvalHistory(snapshot.approvals ?? []),
      snapshot && approvalCard(activeApproval, detail, route.conversation, send, busy || Boolean(historyError)),
      failed,
    ].filter(Boolean));
    status.textContent = busy ? "Waiting for Copilot…" : "";
    syncControls();
    if (scroll) log.scrollTop = log.scrollHeight;
  }

  // Only the latest answer offers its suggestions as buttons (they "disappear after the choice", HAX G8/G9).
  const suggest = text => void send(text);
  const view = (item, index, messages, approval) =>
    message(item, approval, index === messages.length - 1 ? suggest : undefined, busy);

  function renderTurns(messages, approval) {
    const keys = turnKeys(messages);
    if (!sameStart(shownKeys, keys)) {
      turns.replaceChildren(...messages.map((item, index) => view(item, index, messages, approval)));
    } else {
      if (approval !== shownApproval) {  // a draft that stopped being current collapses in place
        messages.slice(0, shownKeys.length).forEach((item, index) => {
          if (hasDraft(item)) {
            turns.children[index]?.replaceWith(view(item, index, messages, approval));
          }
        });
      }
      if (messages.length > shownKeys.length && shownKeys.length > 0) {
        // The previous latest answer loses its buttons once a new turn arrives.
        const last = shownKeys.length - 1;
        turns.children[last]?.replaceWith(view(messages[last], last, messages, approval));
      }
      turns.append(...messages.slice(shownKeys.length).map((item, offset) =>
        view(item, shownKeys.length + offset, messages, approval)));
    }
    shownKeys = keys;
    shownApproval = approval;
  }

  async function loadHistory() {
    loadingHistory = true;
    historyError = null;
    render();
    try {
      const latest = await request(historyPath(customer, route.conversation), {signal: context.signal});
      snapshot = mergeHistory(snapshot, latest);
      if (!route.hasContext && !context.initialHistory?.snapshot && (snapshot.invoice_number || snapshot.origin_tab)) {
        context.navigate(chatUrl(customer, route.conversation, snapshot.invoice_number, snapshot.origin_tab), {replace: true, focus: false});
      }
    } catch (error) {
      if (error.name === "AbortError") return false;
      historyError = error;
    } finally {
      loadingHistory = false;
      if (context.isCurrent()) render(true);
    }
    return !historyError;
  }

  async function loadEarlier() {
    if (busy || loadingEarlier || !snapshot?.has_more_before || !context.isCurrent()) return;
    const before = snapshot.messages[0]?.message_id;
    if (before == null) return;
    loadingEarlier = true;
    loadEarlierButton.setAttribute("aria-disabled", "true");
    earlierStatus.textContent = "Loading earlier messages…";
    try {
      const page = await request(historyPath(customer, route.conversation, {before}), {signal: context.signal});
      if (!context.isCurrent()) return;
      // A send can refresh history while this request is in flight. Apply only to the same boundary.
      if (snapshot.messages[0]?.message_id !== before) return;
      const anchor = stream.querySelector(`[data-message-id="${before}"]`);
      const anchorTop = anchor?.getBoundingClientRect().top;
      const focusAnchor = document.activeElement === loadEarlierButton;
      snapshot = {...snapshot, messages: [...page.messages, ...snapshot.messages], has_more_before: page.has_more_before};
      turns.prepend(...page.messages.map(item => message(item, shownApproval)));
      shownKeys = turnKeys(snapshot.messages);
      earlier.hidden = !page.has_more_before;
      if (anchor && anchorTop != null) log.scrollTop += anchor.getBoundingClientRect().top - anchorTop;
      if (focusAnchor) anchor?.focus({preventScroll: true});
      earlierStatus.textContent = "";
      context.announce(`${page.messages.length} earlier messages loaded.`);
    } catch (error) {
      if (error.name !== "AbortError") earlierStatus.textContent = `Could not load earlier messages. ${error.message}`;
    } finally {
      loadingEarlier = false;
      loadEarlierButton.removeAttribute("aria-disabled");
      loadEarlierButton.disabled = busy;
      if (earlierStatus.textContent === "Loading earlier messages…") earlierStatus.textContent = "";
    }
  }

  async function send(text, approval_id, retry) {
    if (busy || historyError || !snapshot || !context.isCurrent()) return;
    busy = true;
    executingApprovalId = approval_id ?? null;
    lastError = null;
    retryTurn = null;
    render(true);
    // The collector sees their own message and a typing pill immediately; approvals use the card's state.
    if (!approval_id) echoTurn(text);
    let sent = false;
    // A new conversation gets its id here, so a retry lands in the same conversation.
    const turn = retry ?? {text, approvalId: approval_id, clientRequestId: newTurnId(),
      conversationId: isNew ? `conv_${newTurnId().slice(0, 20)}` : route.conversation};
    try {
      const result = await request("/chat", {method: "POST", customer, body: {
        message: approval_id ? text : text.slice(0, maxLength) + suffix,
        conversation_id: turn.conversationId,
        client_request_id: turn.clientRequestId,
        invoice_number: isNew ? invoice?.number : undefined,
        origin_tab: isNew ? route.tab : undefined,
        approval_id,
        require_approval_target: true,
      }});
      sent = true;
      if (!approval_id && context.draft()?.trim() === text) context.saveDraft("");
      if (!context.isCurrent()) { context.refreshSummaries(route.customer); return; }
      if (isNew) {
        context.navigate(chatUrl(customer, result.conversation_id, invoice?.number, route.tab), {replace: true});
        return;
      }
      if (!approval_id) input.value = "";
      snapshot = {...snapshot, pending_approval: null, messages: [
        ...snapshot.messages, {role: "user", content: approval_id ? text : text + suffix},
        {role: "assistant", content: result.answer, actions_json: JSON.stringify(result.actions),
          schema: result.schema ?? "blocks/1", blocks: result.blocks,
          model_cost_cents: result.model_cost_cents, elapsed_ms: result.elapsed_ms},
      ]};
      executingApprovalId = null;
      // Results remain readable even if the immediate history refresh fails. Only the ledger
      // read can re-enable approvals after a turn.
      if (!await loadHistory()) {
        context.announce("Turn saved. Reload the conversation to restore approval controls.");
      }
      detail = await context.refreshConversationContext(route.customer) ?? detail;
    } catch (error) {
      executingApprovalId = null;
      // A cancelled send (route change) keeps no ghost turn: the optimistic echo is dropped below.
      if (error.name === "AbortError") return;
      if (!context.isCurrent()) { context.refreshSummaries(route.customer); return; }
      if (!isNew) await loadHistory();
      lastError = error;
      // A lost answer (network) or a turn still running (409 + Retry-After) can be retried with the same
      // ids, also from the approval card: the server returns the stored result (ARCH-21, JUDGE-A-25).
      const stillRunning = error.status === 409 && Boolean(error.retryAfter);
      retryTurn = sent || (error.status === 409 && !stillRunning) ? null : turn;
    } finally {
      busy = false;
      executingApprovalId = null;
      if (context.isCurrent()) {
        render(true);
        input.focus({preventScroll: true});
      }
    }
  }
  context.onMeta(meta => {
    if (snapshot) {
      snapshot = {...snapshot, ...meta};
      renderHeading();
    }
  });
  render();
  if (snapshot?.messages.length) requestAnimationFrame(() => {
    if (context.isCurrent()) log.scrollTop = log.scrollHeight;
  });
  if (loadingHistory) void loadHistory();
  return el("section", {class: "chat", "aria-label": "Copilot conversation"}, heading, log, form);
}
