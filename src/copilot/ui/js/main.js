import {approvalsPath, customerPath, historyPath, request} from "./api.js";
import {button, el, empty, errorPanel, link, loading, noticeClose, page, pageH1, viewLoading} from "./dom.js";
import {accountUrl, chatUrl, parse, startRouter} from "./router.js";
import {createStore} from "./store.js";
import {accountHeader, domainTabs, setTabCounts} from "./components/account.js";
import {actionsController} from "./components/actions.js";
import {closeDialogs, dialog} from "./components/dialog.js";
import {conversationHistory} from "./components/history.js";
import {sidebar} from "./components/sidebar.js";
import {systemDialog} from "./components/system.js";
import {activity} from "./views/activity.js";
import {approvals} from "./views/approvals.js";
import {contacts} from "./views/contacts.js";
import {conversation, conversationHeader} from "./views/conversation.js";
import {invoices, showInvoice} from "./views/invoices.js";
import {overview} from "./views/overview.js";
import {payouts} from "./views/payouts.js";

const emptyHistory = () => ({q: "", includeArchived: false, items: null, offset: 0});
// The focused tab is revealed as soon as the strip is laid out, even when it scrolls on a phone.
const revealTab = group =>
  group?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({inline: "nearest", block: "nearest"});
const store = createStore({route: {}, customers: null, clock: null, history: emptyHistory()});
const view = document.querySelector("#view");
const topbar = document.querySelector("#topbar");
const tabSlot = document.querySelector("#tabs");
const railSlot = document.querySelector("#sidebar-slot");
const workspace = document.querySelector("#workspace");
const notice = document.querySelector("#notice");
const narrow = matchMedia("(max-width: 1024px)");
const drafts = new Map();
const invoiceFilters = new Map();
let generation = 0;
let controller;
let railDialog;
let tabGroup = null;
let customersVersion = 0;
let summariesVersion = 0;
let searchTimer;
let toastTimer;

const navigate = startRouter(openRoute, closeDialogs);

// A refused data refresh leaves the previous data serving: say so on every screen until one succeeds (ARCH-46).
const dataBanner = document.querySelector("#data-banner");
void request("/health").then(health => {
  const message = health?.data_refresh?.notice;
  if (message) {
    dataBanner.textContent = message;
    dataBanner.hidden = false;
  }
}).catch(() => {});
const actions = actionsController(refresh, announce);
const historyActions = {
  announce,
  currentCustomer: () => store.get().route.customer,
  load: append => refreshSummaries(store.get().route.customer, append),
  filter: filterHistory,
  updateMeta: updateHistoryMeta,
};
const rail = sidebar(store, {
  openSystem: () => systemDialog(actions),
  refresh, historyActions,
  onNew: () => {
    const route = store.get().route;
    if (route.customer) navigate(chatUrl(route.customer, null, route.invoice, route.tab));
  },
});
railSlot.append(rail.root);

// A transient confirmation: it dismisses itself, and the collector can dismiss it sooner with a real
// button (the toast has no focusable neighbours inside its own box, so it never covers another control).
const dismissNotice = () => {
  clearTimeout(toastTimer);
  notice.replaceChildren();
};
function announce(text) {
  clearTimeout(toastTimer);
  if (!text) {
    notice.replaceChildren();
    return;
  }
  notice.replaceChildren(el("span", {}, text), noticeClose(dismissNotice));
  toastTimer = setTimeout(() => notice.replaceChildren(), 4000);
}

function openRail() {
  if (!narrow.matches) return rail.search.focus();
  if (railDialog?.node.open) return rail.search.focus();
  const box = dialog("Navigate workspace", {side: "left", onClose: () => {
    if (railDialog === box) {
      railSlot.append(rail.root);
      railDialog = null;
    }
  }});
  railDialog = box;
  box.content.classList.add("rail-dialog-content");
  box.content.append(rail.root);
  box.show();
  rail.search.focus();
}

document.addEventListener("keydown", event => {
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k" &&
      ![...document.querySelectorAll("dialog[open]")].some(node => node !== railDialog?.node)) {
    event.preventDefault();
    openRail();
  }
});
narrow.addEventListener("change", () => { if (!narrow.matches && railDialog?.node.open) railDialog.node.close(); });

const menu = () => button("☰", openRail, {class: "mobile-only", "aria-label": "Open accounts and conversations"});

async function loadCustomers() {
  const version = ++customersVersion;
  try {
    const {customers, fx} = await request("/api/customers");
    if (version === customersVersion) store.set({customers, fx, customersError: null});
    return customers;
  } catch (error) {
    if (version === customersVersion) store.set({customersError: error});
    throw error;
  }
}

function filterHistory(filters) {
  clearTimeout(searchTimer);
  ++summariesVersion;
  const {route, history} = store.get();
  store.set({history: {...emptyHistory(), q: history.q, includeArchived: history.includeArchived, ...filters, busy: true}});
  searchTimer = setTimeout(() => refreshSummaries(route.customer), "q" in filters ? 180 : 0);
}

const historyPageSize = 25;
async function refreshSummaries(customer, append = false) {
  const {route, history} = store.get();
  if (!customer || route.customer !== customer || (append && (history.busy || !history.more))) return;
  clearTimeout(searchTimer);
  const version = ++summariesVersion;
  const current = () => version === summariesVersion && store.get().route.customer === customer;
  const offset = append ? history.offset : 0;
  store.set({history: {...history, busy: true, appending: append, error: null}});
  try {
    const {conversations} = await request(historyPath(customer, null, {
      q: history.q, include_archived: history.includeArchived, limit: historyPageSize + 1, offset,
    }));
    if (current()) {
      const page = conversations.slice(0, historyPageSize);
      const prior = append ? history.items : [];
      const seen = new Set(prior.map(item => item.conversation_id));
      store.set({history: {...history, busy: false, error: null,
        items: [...prior, ...page.filter(item => !seen.has(item.conversation_id))],
        offset: offset + page.length, more: conversations.length > page.length}});
    }
  } catch (error) {
    if (current()) store.set({history: {...history, busy: false, error, appending: append}});
  }
}

async function updateHistoryMeta(customer, conversation, body) {
  const meta = await request(historyPath(customer, conversation), {method: "PATCH", body});
  store.set({metaUpdate: {customer, conversation, meta}});
  announce(body.archived === undefined ? "Conversation renamed." :
    body.archived ? "Conversation archived." : "Conversation unarchived.");
  await refreshSummaries(customer);
}

async function updateContext(customer, signal) {
  const detail = await request(customerPath(customer), {signal});
  if (store.get().route.customer === customer) {
    store.set({clock: detail.clock.current_utc});
  }
  return detail;
}

// A tab badge says what is waiting: every open or failed approval draft for this account is actionable.
async function approvalCount(customer, signal) {
  const [open, failed] = await Promise.all([
    request(approvalsPath(customer, {state: "open"}), {signal}),
    request(approvalsPath(customer, {state: "failed"}), {signal}),
  ]);
  return (open.approvals?.length ?? 0) + (failed.approvals?.length ?? 0);
}

async function refreshConversationContext(customer) {
  const summary = refreshSummaries(customer);
  void loadCustomers().catch(() => {});
  const detail = await updateContext(customer).catch(() => null);
  await summary;
  return detail;
}

async function refresh({keepDialog = false} = {}) {
  if (keepDialog && document.querySelector("dialog[open]")) {
    const {customer} = store.get().route;
    if (customer) await refreshConversationContext(customer);
    return;
  }
  await openRoute(parse(), false, true);
}

async function openRoute(route, focus = false, force = false) {
  const token = ++generation;
  const current = () => generation === token;
  controller?.abort();
  controller = new AbortController();
  const {signal} = controller;
  const previous = store.get().route;
  if (route.customer !== previous.customer) {
    clearTimeout(searchTimer);
    ++summariesVersion;
    store.set({route, history: {...emptyHistory(), busy: Boolean(route.customer)}});
  } else store.set({route});
  tabSlot.replaceChildren();
  tabGroup = null;
  view.removeAttribute("role");
  view.removeAttribute("aria-labelledby");
  view.scrollTop = 0;
  topbar.replaceChildren(menu(), el("strong", {}, "Collections Workspace"));
  topbar.className = "";
  if (focus) workspace.focus({preventScroll: true});
  if (route.kind !== "recent") view.replaceChildren(route.kind === "home"
    ? pageH1("Collections Workspace", "Quellbrook", loading("Loading workspace…"))
    : viewLoading("Loading workspace…"));

  const shouldLoadCustomers = force || !store.get().customers;
  const accounts = shouldLoadCustomers ? loadCustomers() : Promise.resolve(store.get().customers);
  // Account reads are independent of the sidebar account list.
  void accounts.catch(() => {});
  if (route.customer && (route.customer !== previous.customer || force || previous.draft)) {
    void refreshSummaries(route.customer);
  }
  if (!route.customer || route.kind === "recent") {
    void request("/health", {signal}).then(health => {
      if (current()) store.set({clock: health.current_utc});
    }).catch(() => {});
  }

  try {
    if (route.kind === "home") {
      const customers = await accounts;
      if (!current()) return;
      const customer = customers.find(item => !item.churned && item.effective_overdue_cents > 0) ?? customers[0];
      if (customer) navigate(accountUrl(customer.customer_id), {replace: true, focus});
      else view.replaceChildren(pageH1("Collections Workspace", "Select an account to begin.", empty("No accounts are available.")));
      return;
    }
    if (route.kind === "redirect") {
      navigate(route.to, {replace: true, focus});
      return;
    }
    if (route.kind === "new-chat") {
      navigate(chatUrl(route.customer, null, route.invoice), {replace: true, focus});
      return;
    }
    if (route.kind === "recent") {
      const history = conversationHistory(historyActions);
      // Name the account and offer the way back, as the chat view does (UX-25).
      const account = route.customer ? (await accounts)?.find(item => item.customer_id === route.customer) : null;
      if (!current()) return;
      view.replaceChildren(pageH1("Conversation history",
        account ? `Recent conversations for ${account.name}.` : "Recent conversations for the selected account.",
        account && link(`← Back to ${account.name}`, accountUrl(account.customer_id), {class: "button back-link"}),
        history.controls, history.status, history.rows));
      history.render(store.get());
      const unsubscribe = store.subscribe((state, previousState) => {
        if (state.history !== previousState.history || state.clock !== previousState.clock) history.render(state);
      });
      signal.addEventListener("abort", unsubscribe, {once: true});
      return;
    }
    if (route.kind === "missing") {
      // An unknown page under an account still names it and links back (UX-30).
      const account = route.customer ? (await accounts)?.find(item => item.customer_id === route.customer) : null;
      if (!current()) return;
      view.replaceChildren(pageH1("Page not found",
        account ? `There is no such page for ${account.name}.` : "Choose an account from the sidebar to continue.",
        account && link(`← Back to ${account.name}`, accountUrl(account.customer_id), {class: "button back-link"})));
      return;
    }
    if (route.kind === "account") {
      tabGroup = domainTabs(route);
      tabSlot.append(tabGroup);
      view.setAttribute("role", "tabpanel");
      view.setAttribute("aria-labelledby", `tab-${route.tab}`);
      if (!focus && previous.kind === "account" && previous.tab !== route.tab) {
        tabGroup.querySelector('[aria-selected="true"]').focus({preventScroll: true});
      }
    }
    const detail = await updateContext(route.customer, signal);
    if (!current()) return;
    if (route.kind === "account" && tabGroup) {
      // The active tab is revealed once the sheet is laid out, even when the strip scrolls on a phone.
      revealTab(tabGroup);
      // The Invoices and Approvals tabs carry what is waiting, so the collector sees it without opening them.
      const counts = {invoices: detail.invoices.filter(i => i.effective_is_overdue && i.effective_outstanding_cents > 0).length};
      setTabCounts(tabGroup, counts);
      revealTab(tabGroup);
      void approvalCount(route.customer, signal).then(n => {
        if (current()) setTabCounts(tabGroup, {...counts, approvals: n});
      }).catch(() => {});
    }
    if (route.kind === "chat") {
      let initialHistory;
      if (!route.draft && !route.hasContext) {
        // Bare bookmarks also restore the first-turn context. History failures still
        // use the conversation screen's own retry controls.
        try {
          initialHistory = {snapshot: await request(historyPath(route.customer, route.conversation), {signal})};
        } catch (error) {
          initialHistory = {error};
        }
        if (!current()) return;
        const saved = initialHistory.snapshot;
        if (saved) route = {...route, invoice: saved.invoice_number, tab: saved.origin_tab ?? route.tab};
      }
      topbar.className = "chat-bar";
      topbar.replaceChildren(...conversationHeader(detail, route, menu()));
      const key = route.draft ? `draft:${route.customer}` : `${route.customer}/${route.conversation}`;
      view.replaceChildren(conversation(detail, route, {
        signal, isCurrent: current, navigate, announce, refreshSummaries, refreshConversationContext, initialHistory,
        historyActions,
        onMeta(callback) {
          const unsubscribe = store.subscribe((state, previousState) => {
            const update = state.metaUpdate;
            if (update !== previousState.metaUpdate && update.customer === route.customer &&
                update.conversation === route.conversation) callback(update.meta);
          });
          signal.addEventListener("abort", unsubscribe, {once: true});
        },
        draft: () => drafts.get(key), saveDraft: text => text ? drafts.set(key, text) : drafts.delete(key),
      }));
      return;
    }
    topbar.className = "account-bar";
    topbar.replaceChildren(...accountHeader(detail, route, actions, menu()));
    const invoiceContext = {actions, filter: invoiceFilters.get(route.customer),
      setFilter: value => invoiceFilters.set(route.customer, value),
      onInvoiceClose: () => {
        if (!current() || !route.invoice) return;
        navigate(accountUrl(route.customer, route.tab), {replace: true, focus: false});
      }};
    const content = {
      overview: () => overview(detail), invoices: () => invoices(detail, route, invoiceContext),
      contacts: () => contacts(detail, actions), payouts: () => payouts(detail), activity: () => activity(detail),
      approvals: () => approvals(detail, route, {signal, isCurrent: current}),
    };
    view.replaceChildren(content[route.tab]());
    if (route.tab === "invoices") showInvoice(detail, route, invoiceContext);
    if (!route.invoice && previous.tab === "invoices" && previous.invoice && route.tab === "invoices") {
      [...view.querySelectorAll(".invoice-link")].find(a => a.textContent === previous.invoice)?.focus();
    }
  } catch (error) {
    if (!current() || error.name === "AbortError") return;
    view.replaceChildren(pageH1("Workspace unavailable", "Select another account or retry this route.", errorPanel(error, refresh)));
  }
}

void openRoute(parse());
