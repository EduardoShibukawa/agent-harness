import {button, el, empty, errorPanel, link, loading} from "../dom.js";
import {collectionStatus, localTime, money, relationshipBadge, shortTime, usdEquivalentCents, utc} from "../format.js";
import {accountUrl, recentUrl} from "../router.js";
import {conversationHistory} from "./history.js";

const byName = (a, b) => a.name.localeCompare(b.name, "en", {sensitivity: "base"});
// "Overdue $" ranks every account in USD equivalent (CAD at the export's rate); each row still shows its own currency.
export const sorters = {
  dpd: () => (a, b) => (b.effective_overdue_cents > 0 ? b.effective_max_days_past_due : -1)
    - (a.effective_overdue_cents > 0 ? a.effective_max_days_past_due : -1) || byName(a, b),
  overdue: fx => (a, b) => usdEquivalentCents(b.effective_overdue_cents, b.currency, fx?.USD_CAD)
    - usdEquivalentCents(a.effective_overdue_cents, a.currency, fx?.USD_CAD) || byName(a, b),
  name: () => byName,
};

export const countLabel = (n, noun) => `${n} ${noun}${n === 1 ? "" : "s"} shown`;
// Only a changed count is announced.
const setCount = (node, text) => { if (node.textContent !== text) node.textContent = text; };

export function sidebar(store, {openSystem, refresh, onNew, historyActions}) {
  // The lists re-render on every keystroke; a screen reader hears only the counts (UX-09). The
  // conversation history announces its own count through its status line.
  const accounts = el("div", {class: "rail-scroll"});
  const accountCount = el("p", {class: "sr-only", role: "status", "aria-live": "polite"});
  const history = conversationHistory(historyActions, {rail: true});
  const search = el("input", {type: "search", placeholder: "Search accounts…", "aria-label": "Search accounts",
    oninput: renderAccounts, onkeydown: event => {
      if (event.key === "ArrowDown") { event.preventDefault(); accounts.querySelector("a")?.focus(); }
      if (event.key === "Enter") accounts.querySelector("a")?.click();
    }});
  // Work the riskiest accounts first: sort by days past due or overdue amount, or show only overdue ones.
  const sort = el("select", {"aria-label": "Sort accounts", onchange: renderAccounts},
    [["dpd", "Days late"], ["overdue", "Overdue $"], ["name", "Name"]].map(([value, text]) =>
      el("option", {value}, text)));
  const show = el("select", {"aria-label": "Filter accounts", onchange: renderAccounts},
    [["all", "All"], ["overdue", "Overdue"], ["90", "90+ days"]].map(([value, text]) =>
      el("option", {value}, text)));
  const newAction = button("+ New conversation", onNew);
  const recent = link("Conversation history", recentUrl(), {class: "small"});
  // A real navigation (no data-route) so the browser loads /ui/switch, which sets the cookie and 303s to /.
  const newWorkspace = el("a", {href: "/ui/switch?to=web", class: "small"}, "Try the new workspace");
  const clock = el("time", {class: "small"});
  // The footer stays one row: a status dot, the compact clock and the System button (02-focused-overview).
  const clockDot = el("span", {class: "dot", "aria-hidden": "true"});
  const root = el("nav", {class: "sidebar", "aria-label": "Accounts and conversations"},
    el("header", {class: "brand"}, el("span", {class: "brand-mark", "aria-hidden": "true"}, "Q"), "Quellbrook"),
    el("section", {class: "rail-region", "aria-label": "Accounts"}, el("h2", {class: "label"}, "Accounts"), search,
      el("div", {class: "row rail-controls"}, sort, show), accountCount, accounts),
    el("section", {class: "rail-region", "aria-label": "Conversations"},
      el("div", {class: "row spread"}, el("h2", {class: "label"}, "Conversations"), recent),
      newAction, history.controls, history.rows, history.status, newWorkspace),
    el("footer", {class: "row spread sidebar-footer"}, el("span", {class: "row"}, clockDot, clock),
      button("System", openSystem)));

  function renderAccounts() {
    const {customers, customersError, route, fx} = store.get();
    const term = search.value.trim().toLowerCase();
    const minDays = {all: -1, overdue: 0, 90: 90}[show.value];
    const filtered = customers?.filter(c => [c.name, c.customer_id, c.legacy_code].some(
      field => String(field ?? "").toLowerCase().includes(term))
      && (minDays < 0 || (c.effective_overdue_cents > 0 && c.effective_max_days_past_due > minDays)));
    filtered?.sort(sorters[sort.value](fx));
    const rows = customersError ? [errorPanel(customersError, refresh)] : !filtered ? [loading("Loading accounts…")]
      : !filtered.length ? [empty(term ? "No accounts match your search." : "No accounts available.")]
        : items(filtered, route);
    accounts.replaceChildren(...rows);
    accounts.querySelector('[aria-current="page"]')?.scrollIntoView?.({block: "nearest"});
    setCount(accountCount, filtered && !customersError ? countLabel(filtered.length, "account") : "");
  }

  function items(filtered, route) {
    return filtered.map(c => {
      const [status, color] = collectionStatus(c.effective_max_days_past_due, c.effective_overdue_cents,
        c.effective_outstanding_cents, true);
      const relation = relationshipBadge(c);
      // The dot carries the risk at a glance; the open account reads indigo, a paid-up one stays grey.
      const tone = c.effective_overdue_cents > 0 ? color : c.customer_id === route.customer ? "indigo" : "muted";
      return link([
        el("div", {class: "row"},
          el("span", {class: "dot", "data-tone": tone, "aria-hidden": "true"}),
          el("strong", {class: "truncate", title: c.name}, c.name)),
        el("div", {class: "rail-row small"},
          el("span", {class: `truncate ${color}`}, relation ? `${status} · ${relation[0]}` : status),
          el("span", {class: "mono truncate", title: "Overdue"}, money(c.effective_overdue_cents, c.currency)))],
      accountUrl(c.customer_id), {class: "rail-item", "aria-current": c.customer_id === route.customer ? "page" : null});
    });
  }

  function renderClock(current) {
    clock.textContent = current ? shortTime(current) : "Virtual clock —";
    clock.title = current ? `Virtual clock ${localTime(current)} · ${utc(current)}` : "";
    clockDot.setAttribute("data-tone", current ? "good" : "muted");
    if (current) clock.dateTime = current;
  }

  store.subscribe((state, previous) => {
    const {route, clock: current} = state;
    if (state.customers !== previous.customers || state.customersError !== previous.customersError ||
        route.customer !== previous.route.customer) renderAccounts();
    if (route !== previous.route || state.history !== previous.history || current !== previous.clock) {
      newAction.disabled = !route.customer || route.kind === "missing";
      recent.href = recentUrl(route.customer);
      history.render(state);
    }
    renderClock(current);
  });
  renderAccounts();
  renderClock(store.get().clock);
  newAction.disabled = !store.get().route.customer;
  return {root, search};
}
