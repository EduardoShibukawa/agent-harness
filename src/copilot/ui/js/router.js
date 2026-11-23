export const tabs = ["overview", "invoices", "contacts", "payouts", "activity", "approvals"];

export function parse(url = new URL(location.href)) {
  let parts;
  try { parts = url.pathname.split("/").filter(Boolean).map(decodeURIComponent); }
  catch { return {kind: "missing"}; }
  const invoice = url.searchParams.get("invoice");
  if (!parts.length) return {kind: "home"};
  if (parts.length === 1 && parts[0] === "conversations") return {kind: "recent", customer: url.searchParams.get("customer")};
  const [prefix, customer, tab, conversation] = parts;
  if (prefix === "c" && customer) {
    // Every /c/<id>/<x> shape lands somewhere useful (UX-28, UX-30): sibling URLs redirect, and an unknown
    // one is a not-found page that still names the account and links back to it.
    if (parts.length === 2) return {kind: "redirect", to: accountUrl(customer)};
    if (parts.length === 3 && tab === "conversations") return {kind: "redirect", to: recentUrl(customer)};
    if (parts.length === 3 && tabs.includes(tab)) return {kind: "account", customer, tab, invoice};
    // "/c/<id>/chat" (an edited or shared URL) opens a new conversation, never "Page not found" (UX-28).
    if (parts.length === 3 && tab === "chat") return {kind: "new-chat", customer, invoice};
    if (parts.length === 4 && tab === "chat" && conversation) {
      const from = url.searchParams.get("from");
      const draft = conversation === "new" && url.searchParams.get("draft") === "1";
      const hasContext = url.searchParams.has("invoice") || tabs.includes(from);
      return {kind: "chat", customer, conversation, draft, invoice, hasContext, tab: tabs.includes(from) ? from : "overview"};
    }
    return {kind: "missing", customer};
  }
  return {kind: "missing"};
}

const accountBase = id => `/c/${encodeURIComponent(id)}`;
const query = entries => {
  const params = new URLSearchParams(Object.entries(entries).filter(([, value]) => value));
  return params.size ? `?${params}` : "";
};
export const accountUrl = (id, tab = "overview", invoice) => `${accountBase(id)}/${tab}${query({invoice})}`;
export const chatUrl = (id, conversation, invoice, tab) =>
  `${accountBase(id)}/chat/${encodeURIComponent(conversation ?? "new")}${query({draft: conversation == null ? "1" : null, invoice, from: tab})}`;
export const recentUrl = customer => `/conversations${query({customer})}`;

export function startRouter(onRoute, beforeNavigate) {
  function navigate(url, {replace = false, focus = true} = {}) {
    beforeNavigate();
    history[replace ? "replaceState" : "pushState"](null, "", url);
    onRoute(parse(), focus);
  }
  document.addEventListener("click", event => {
    const anchor = event.target.closest("a[data-route]");
    if (!anchor || event.defaultPrevented || event.button !== 0 || event.ctrlKey ||
        event.metaKey || event.shiftKey || event.altKey || anchor.target) return;
    event.preventDefault();
    navigate(anchor.href, {focus: anchor.getAttribute("role") !== "tab"});
  });
  window.addEventListener("popstate", () => {
    beforeNavigate();
    onRoute(parse(), true);
  });
  return navigate;
}
