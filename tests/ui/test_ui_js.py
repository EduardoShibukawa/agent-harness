"""UI behaviour checked by running the real ES modules in Node (skipped when Node is not installed)."""

from __future__ import annotations

import importlib.util
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
UI_JS = ROOT / "src" / "copilot" / "ui" / "js"
NODE = shutil.which("node")
pytestmark = pytest.mark.skipif(NODE is None, reason="Node.js is not installed")

# The content-parity probes live in the browser smoke script; import it so the Python probe helpers can
# be exercised with a mocked page/JS/network layer, asserting behaviour (findings + hard failure).
_SMOKE_SPEC = importlib.util.spec_from_file_location(
    "_ui_smoke_under_test", ROOT / "harness" / "scripts" / "ui_smoke.py"
)
assert _SMOKE_SPEC is not None and _SMOKE_SPEC.loader is not None
smoke = importlib.util.module_from_spec(_SMOKE_SPEC)
sys.modules["_ui_smoke_under_test"] = smoke
_SMOKE_SPEC.loader.exec_module(smoke)

# A full legacy Overview: every parity label, the derived money figure and the copilot entry point.
LEGACY_OVERVIEW_TEXT = (
    "Overview Review the next collection decision for this account. "
    "Needs attention QL-01702 45 days overdue $1,893.81 USD "
    "Recommended step Draft the follow-up Open invoices "
    "Outstanding $3,779.06 USD Overdue $3,172.21 USD "
    "Net settled · 30d $1,498.73 USD "
    "Aging breakdown Total $3,172.21 USD Recent activity View log "
    "Quick actions Review invoices Contact options Bank settlement Approval inbox "
    "Billing export · 2031-03-31 Ask Copilot"
)
# The web KPI-only stub the regression report found: no 30-day label, no action content, no copilot entry.
WEB_STUB_OVERVIEW_TEXT = (
    "Overview Review the next collection decision for this account. "
    "Outstanding Overdue Net settled Billing export · 2031-03-31"
)


def run_js(script: str, data: object = None, *, tz: str | None = None) -> object:
    """Run an ES module snippet with `data` on stdin; it prints JSON to stdout."""
    prelude = (
        "const input = JSON.parse(require('fs').readFileSync(0, 'utf8') || 'null');\n"
        f"const ui = path => import('{UI_JS.as_uri()}/' + path);\n"
    )
    wrapped = f"{prelude}(async () => {{ {script} }})().catch(err => {{ console.error(err); process.exit(1); }});"
    out = subprocess.run(
        [NODE, "-e", wrapped],
        input=json.dumps(data),
        capture_output=True,
        text=True,
        timeout=30,
        env={**os.environ, **({"TZ": tz} if tz else {})},
    )
    if out.returncode != 0:
        raise RuntimeError(f"Node script failed ({out.returncode}):\n{out.stderr}")
    return json.loads(out.stdout)


# --- JUDGE-A-19: "Overdue $" ranks CAD and USD accounts on one scale -----------------------------
def test_worklist_overdue_sort_uses_usd_equivalent(chat_app_factory):
    body = chat_app_factory().get("/api/customers").json()
    assert body["fx"] == {"USD_CAD": 1.37}
    customers = body["customers"]
    assert {c["currency"] for c in customers} == {"USD", "CAD"}
    ranked = run_js(
        "const {sorters} = await ui('components/sidebar.js');"
        "console.log(JSON.stringify(input.customers.sort(sorters.overdue(input.fx)).map(c => c.customer_id)));",
        body,
    )

    def usd(c):
        return c["effective_overdue_cents"] / (1.37 if c["currency"] == "CAD" else 1)

    expected = sorted(customers, key=lambda c: (-usd(c), c["name"].lower()))
    assert ranked == [c["customer_id"] for c in expected]
    # Raw cents would put C$1,300 above US$1,000; in USD it is ~US$949, so it ranks below.
    pair = [
        {"customer_id": "cad", "name": "A", "currency": "CAD", "effective_overdue_cents": 130000},
        {"customer_id": "usd", "name": "B", "currency": "USD", "effective_overdue_cents": 100000},
    ]
    assert run_js(
        "const {sorters} = await ui('components/sidebar.js');"
        "console.log(JSON.stringify(input.sort(sorters.overdue({USD_CAD: 1.37})).map(c => c.customer_id)));",
        pair,
    ) == ["usd", "cad"]


# --- UX-10: one money style and local times on panels ---------------------------------------------
def test_panels_format_money_exactly_like_the_chat():
    pytest.importorskip("altpay", reason="product package not vendored in this repo")
    from src.copilot.tools.base import fmt_money

    cases = [[377906, "USD"], [66090182, "CAD"], [1, "USD"], [0, "USD"], [-1200, "CAD"], [101314311, "USD"]]
    got = run_js(
        "const {money} = await ui('format.js');console.log(JSON.stringify(input.map(([c, cur]) => money(c, cur))));",
        cases,
    )
    assert got == [fmt_money(c, cur) for c, cur in cases]
    assert got[0] == "$3,779.06 USD"


def test_panel_times_are_local_and_utc_stays_in_audit_views():
    got = run_js(
        "const {localTime, utc} = await ui('format.js');"
        "console.log(JSON.stringify([localTime('2031-03-31T14:00:00Z'), localTime('2031-03-31T15:05:00Z', 'America/Denver'),"
        " localTime('2031-03-31T14:00:00Z', 'Mars/Olympus'), utc('2031-03-31T14:00:00Z')]));",
        tz="America/Sao_Paulo",
    )
    collector, contact, unknown_zone, audit = got
    assert "31 Mar 2031" in collector and "11:00" in collector and "UTC" not in collector
    assert "09:05" in contact and "MDT" in contact
    assert unknown_zone == collector  # an unknown zone falls back to the collector's own
    assert audit == "2031-03-31 14:00:00 UTC"
    ui = UI_JS.parent
    panels = [
        "views/activity.js",
        "views/conversation.js",
        "views/contacts.js",
        "components/approval.js",
        "components/actions.js",
    ]
    for rel in panels:  # panels never print raw UTC text; the system (audit) panel does
        text = (UI_JS / rel).read_text()
        assert "${utc(" not in text and "}, utc(" not in text, rel
    assert "utc(" in (UI_JS / "components" / "system.js").read_text()
    assert "USD 0." not in "".join(p.read_text() for p in ui.rglob("*.js"))


# --- UX-11: the markdown the answers emit renders ------------------------------------------------
def test_markdown_lists_italic_and_links():
    text = (
        "**No reply** to any of the 6 touches so far.\n\n"
        "_6 touch(es) since 2031-01-01_ via `invoice_reminder` and invoice_reminder\n"
        "- first item with https://pay.altpay.local/l/lnk_1.\n"
        "- second **bold** item\n"
        "1. ordered"
    )
    blocks, tokens = run_js(
        "const {parseBlocks, inlineTokens} = await ui('components/markdown.js');"
        "console.log(JSON.stringify([parseBlocks(input), parseBlocks(input).map(b => b.text ?? b.items).flat()"
        ".map(t => inlineTokens(t))]));",
        text,
    )
    assert [b["type"] for b in blocks] == ["paragraph", "paragraph", "list", "list"]
    assert blocks[2]["items"] == ["first item with https://pay.altpay.local/l/lnk_1.", "second **bold** item"]
    assert blocks[3]["ordered"] is True
    flat = [t for line in tokens for t in line]
    assert {"type": "em", "text": "6 touch(es) since 2031-01-01"} in flat
    assert {"type": "code", "text": "invoice_reminder"} in flat
    assert not any(t["type"] == "em" and "reminder" in t["text"] for t in flat)  # snake_case is not italic
    link = next(t for t in flat if t["type"] == "link")
    assert link["href"] == "https://pay.altpay.local/l/lnk_1"  # trailing period is not part of the URL
    assert {"type": "strong", "text": "bold"} in flat


# --- JUDGE-A-20: a scheduled send counts in the week it goes out --------------------------------
def test_approval_card_counts_touches_in_the_send_week():
    drafts = [
        {"params": {"route": "email"}},
        {
            "params": {
                "route": "scheduled_sms",
                "touch_week": {"week_start": "2031-04-07", "manual_touches": 0, "current": False},
            }
        },
        {
            "params": {
                "route": "scheduled_sms",
                "touch_week": {"week_start": "2031-03-31", "manual_touches": 2, "current": True},
            }
        },
        {"params": {"route": "link_only"}},
    ]
    notes = run_js(
        "const {touchNote} = await ui('components/approval.js');"
        "console.log(JSON.stringify(input.map(p => touchNote(p, 2))));",
        drafts,
    )
    assert notes == [
        "Counts as manual touch 3 this week (limit 2) · cannot be undone once sent",
        "Counts as manual touch 1/2 the week of 2031-04-07 · cannot be undone once sent",
        "Counts as manual touch 3 this week (limit 2) · cannot be undone once sent",
        None,
    ]


def test_history_groups_by_collector_local_day_and_keeps_order():
    assert run_js(
        "const {groupByDay} = await ui('components/history.js');"
        "const items = input.map((last_message_at_utc, id) => ({id, last_message_at_utc}));"
        "console.log(JSON.stringify([...groupByDay(items, new Date('2031-03-31T18:00:00Z'))]"
        ".map(([label, items]) => [label, items.map(x => x.id)])));",
        ["2031-03-31T16:00:00Z", "2031-03-31T07:00:00Z", "2031-03-31T03:00:00Z", "2031-03-30T01:00:00Z"],
        tz="America/Los_Angeles",
    )[:2] == [["Today", [0, 1]], ["Yesterday", [2]]]


def test_history_queries_and_selected_conversation_deep_link():
    result = run_js(
        "const {historyPath} = await ui('api.js'); const {chatUrl, parse} = await ui('router.js');"
        "const url = new URL(chatUrl('cus_test', 'conv_1', 'QL-01234', 'invoices'), 'http://localhost');"
        "const query = new URL(historyPath('cus_test', null, {q:'100%_ É', include_archived:false, offset:0}), url.origin);"
        "const earlier = historyPath('cus_test', 'conv_1', {before:9});"
        "console.log(JSON.stringify([Object.fromEntries(query.searchParams), parse(url), earlier]));",
    )
    assert result == [
        {"q": "100%_ É", "include_archived": "false", "offset": "0"},
        {
            "kind": "chat",
            "customer": "cus_test",
            "conversation": "conv_1",
            "draft": False,
            "invoice": "QL-01234",
            "hasContext": True,
            "tab": "invoices",
        },
        "/api/customers/cus_test/conversations/conv_1?before=9",
    ]


def test_chat_refresh_keeps_already_loaded_earlier_messages_without_duplicates():
    result = run_js(
        "const {mergeHistory} = await ui('views/conversation.js');"
        "const messages = (...ids) => ids.map(message_id => ({message_id}));"
        "const previous = {messages: messages(2,3,4,5), has_more_before:false, pending_approval:{approval_id:'stale'}};"
        "const latest = {messages: messages(4,5,6), has_more_before:true, archived:false, pending_approval:null};"
        "const separate = {...latest, messages:messages(10,11)};"
        "console.log(JSON.stringify([mergeHistory(previous, latest), mergeHistory(previous, separate)]));",
    )
    assert result == [
        {
            "messages": [{"message_id": i} for i in [2, 3, 4, 5, 6]],
            "has_more_before": False,
            "archived": False,
            "pending_approval": None,
        },
        {
            "messages": [{"message_id": i} for i in [10, 11]],
            "has_more_before": True,
            "archived": False,
            "pending_approval": None,
        },
    ]


# --- Phase 3: versioned blocks, registry dispatch and accessible fallbacks -----------------------
DOM_SHIM = """
const makeNode = (tag) => {
  const listeners = {};
  const node = {
    tag, attrs: {}, children: [], value: "", open: false, readOnly: false, hidden: false,
    tabIndex: ["a", "button", "input", "select", "textarea", "summary"].includes(tag) ? 0 : -1,
    tagName: tag.toUpperCase(),
    get disabled() { return Object.prototype.hasOwnProperty.call(this.attrs, "disabled"); },
    set disabled(v) { if (v) this.attrs.disabled = ""; else delete this.attrs.disabled; },
    get textContent() {
      return this.children.map(c => (typeof c === "string" || typeof c === "number") ? String(c) : (c?.textContent ?? "")).join("");
    },
    set textContent(v) { this.children = v === "" || v == null ? [] : [String(v)]; },
    setAttribute(key, value) {
      this.attrs[key] = String(value);
      if (key === "value" && !this.value) this.value = String(value);
    },
    getAttribute(key) { return Object.prototype.hasOwnProperty.call(this.attrs, key) ? this.attrs[key] : null; },
    hasAttribute(key) { return Object.prototype.hasOwnProperty.call(this.attrs, key); },
    removeAttribute(key) { delete this.attrs[key]; },
    append(...items) {
      const flat = items.flat(Infinity).filter(x => x != null && x !== false);
      for (const item of flat) if (item && typeof item === "object") item.parent = this;
      this.children.push(...flat);
      if (this.tag === "select" && !this.value) {
        const opt = this.children.find(c => c && typeof c === "object" && c.tag === "option");
        if (opt) this.value = opt.attrs.value ?? opt.textContent;
      }
    },
    prepend(...items) {
      const flat = items.flat(Infinity).filter(x => x != null && x !== false);
      for (const item of flat) if (item && typeof item === "object") item.parent = this;
      this.children.unshift(...flat);
    },
    replaceChildren(...items) {
      this.children = items.flat(Infinity).filter(x => x != null && x !== false);
      for (const item of this.children) if (item && typeof item === "object") item.parent = this;
    },
    replaceWith(...items) {
      const flat = items.flat(Infinity).filter(x => x != null && x !== false);
      const parent = this.parent;
      if (!parent) return;
      const index = parent.children.indexOf(this);
      if (index < 0) return;
      for (const item of flat) if (item && typeof item === "object") item.parent = parent;
      parent.children.splice(index, 1, ...flat);
    },
    remove() {
      const parent = this.parent ?? (global.document?.body?.contains(this) ? global.document.body : null);
      if (parent?.children) parent.children = parent.children.filter(c => c !== this);
      this.parent = null;
    },
    closest() { return null; },
    contains(other) {
      if (!other) return false;
      if (other === this) return true;
      return this.children.some(c => c && typeof c === "object" && c.contains?.(other));
    },
    select() {},
    addEventListener(type, fn) { (listeners[type] ??= []).push(fn); },
    dispatchEvent(event) {
      const ev = { defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, target: this, ...event };
      for (const fn of [...(listeners[ev.type] ?? [])]) fn(ev);
      return !ev.defaultPrevented;
    },
    click() {
      if (this.disabled) return;
      this.dispatchEvent({ type: "click" });
    },
    input(val) {
      if (this.disabled || this.readOnly) return;
      this.value = String(val);
      this.dispatchEvent({ type: "input" });
    },
    change(val) {
      if (this.disabled) return;
      this.value = String(val);
      this.dispatchEvent({ type: "change" });
    },
    requestSubmit() {
      this.dispatchEvent({ type: "submit" });
    },
    showModal() { this.open = true; this.attrs.open = ""; },
    close() {
      this.open = false;
      delete this.attrs.open;
      this.dispatchEvent({ type: "close" });
    },
    focus() { if (global.document) global.document.activeElement = this; },
    getClientRects() { return [{ width: 100, height: 20 }]; },
    getBoundingClientRect() { return { top: 0, left: 0, right: 100, bottom: 20, width: 100, height: 20 }; },
    matches(sel) {
      if (sel === ":disabled") return this.disabled;
      if (sel === "dialog[open]") return this.tag === "dialog" && this.open;
      if (sel === "dialog[open].drawer:not(.left)") {
        const cls = (this.attrs.class || "").split(/\\s+/);
        return this.tag === "dialog" && this.open && cls.includes("drawer") && !cls.includes("left");
      }
      if (sel === "[tabindex]") return Object.prototype.hasOwnProperty.call(this.attrs, "tabindex");
      if (sel === "a[href]") return this.tag === "a" && Object.prototype.hasOwnProperty.call(this.attrs, "href");
      if (sel.startsWith("#")) return this.attrs.id === sel.slice(1);
      const attribute = sel.match(/^\\[([\\w-]+)(?:="([^"]*)")?\\]$/);
      if (attribute) {
        const value = this.attrs[attribute[1]];
        return attribute[2] === undefined ? value !== undefined : value === attribute[2];
      }
      if (sel.startsWith(".")) return (this.attrs.class || "").split(/\\s+/).includes(sel.slice(1));
      return sel.split(",").map(s => s.trim()).includes(this.tag);
    },
    querySelectorAll(sel) {
      const parts = sel.split(",").map(s => s.trim()).filter(Boolean);
      const out = [];
      const walk = n => {
        if (!n || typeof n !== "object") return;
        for (const ch of n.children ?? []) {
          if (ch && typeof ch === "object") {
            if (parts.some(p => ch.matches?.(p))) out.push(ch);
            walk(ch);
          }
        }
      };
      walk(this);
      return out;
    },
    querySelector(sel) { return this.querySelectorAll(sel)[0] ?? null; },
  };
  return node;
};
const bodyNode = makeNode("body");
global.document = {
  body: bodyNode,
  activeElement: null,
  createElement(tag) { return makeNode(tag); },
  querySelectorAll(sel) { return bodyNode.querySelectorAll(sel); },
  querySelector(sel) { return bodyNode.querySelector(sel); },
};
global.requestAnimationFrame = fn => fn();
global.CSS = { escape: s => String(s) };
const serialize = node => (typeof node === "string" || typeof node === "number") ? String(node)
  : {tag: node.tag, attrs: node.attrs, value: node.value || undefined, open: node.open || undefined, children: (node.children ?? []).map(serialize)};
"""


def test_block_registry_falls_back_for_unknown_type_and_unknown_version():
    result = run_js(
        DOM_SHIM
        + """
    const {describeBlock, renderBlock, registeredBlocks} = await ui('components/blocks.js');
    const unknown = {id: 'x', type: 'pie', version: 1, payload: {summary: 'Total $1.00 USD'}};
    const old = {id: 'y', type: 'chart', version: 99, payload: {summary: 'Total $2.00 USD'}};
    console.log(JSON.stringify([
      describeBlock(unknown), describeBlock(old),
      renderBlock(unknown).attrs['data-block-fallback'], renderBlock(old).attrs['data-block-fallback'],
      registeredBlocks(),
    ]));
    """
    )
    assert result[0]["renderable"] is False and result[0]["reason"] == "unknown_type"
    assert result[1]["renderable"] is False and result[1]["reason"] == "unknown_version"
    assert result[2] == "unknown_type" and result[3] == "unknown_version"
    assert {"text/1", "table/1", "chart/1", "kpi/1", "receipt/1", "approval/1"} <= set(result[4])


def test_chart_block_has_text_summary_and_keyboard_reachable_data_table():
    payload = {
        "kind": "horizontal_bars",
        "title": "Aging",
        "currency": "USD",
        "total_cents": 150000,
        "total_label": "$1,500.00 USD",
        "summary": "Aging. $1,500.00 USD total. Current: $1,000.00 USD; 90+: $500.00 USD.",
        "items": [
            {"label": "Current", "value_cents": 100000, "value_label": "$1,000.00 USD", "pct": 66.7, "tone": "emerald"},
            {"label": "90+ days", "value_cents": 50000, "value_label": "$500.00 USD", "pct": 33.3, "tone": "rose"},
        ],
    }
    tree = run_js(
        DOM_SHIM
        + """
    const {renderBlock} = await ui('components/blocks.js');
    console.log(JSON.stringify(serialize(renderBlock({id: 'a', type: 'chart', version: 1, payload: input}))));
    """,
        payload,
    )

    def tags(node):
        if not isinstance(node, dict):
            return []
        return [node["tag"]] + sum((tags(child) for child in node.get("children", [])), [])

    def text(node):
        if isinstance(node, (str, int, float)):
            return " " + str(node)
        return " ".join(text(child) for child in node.get("children", []))

    assert "figure" in tags(tree) and "table" in tags(tree) and "details" in tags(tree) and "summary" in tags(tree)
    assert payload["summary"] in text(tree)
    assert payload["items"][0]["value_label"] in text(tree)
    assert payload["items"][1]["value_label"] in text(tree)  # no colour-only encoding
    assert "data-block-type" in tree["attrs"] and tree["attrs"]["data-block-type"] == "chart"


def test_legacy_chart_snapshot_and_new_turn_render_identical_block_dom(chat_app_factory):
    from src.blocks import project_turn_blocks

    with chat_app_factory() as client:
        result = client.post(
            "/chat",
            headers={"X-Customer-Id": "cus_iufrdrca"},
            json={"message": "Show the balance and aging breakdown", "conversation_id": "ui-blocks"},
        ).json()
    legacy = project_turn_blocks(
        {
            "content": result["answer"],
            "actions_json": json.dumps([{"tool": "chart_snapshot", "charts": result["charts"]}]),
            "model_cost_cents": result["model_cost_cents"],
            "elapsed_ms": result["elapsed_ms"],
        }
    )
    new = {"schema": result["schema"], "blocks": result["blocks"]}
    rendered = run_js(
        DOM_SHIM
        + """
    const {renderBlockDocument} = await ui('components/blocks.js');
    console.log(JSON.stringify(input.map(doc => renderBlockDocument(doc).map(serialize))));
    """,
        [legacy, new],
    )
    assert rendered[0] == rendered[1]


def test_conversation_transcript_mounts_every_block_through_the_registry():
    item = {
        "role": "assistant",
        "content": "answer",
        "created_at_utc": None,
        "message_id": 1,
        "actions_json": "[]",
        "model_cost_cents": 0,
        "elapsed_ms": 0,
        "schema": "blocks/1",
        "blocks": [
            {"id": "t", "type": "text", "version": 1, "payload": {"text": "answer"}},
            {
                "id": "tb",
                "type": "table",
                "version": 1,
                "payload": {
                    "title": "Open invoices",
                    "columns": [
                        {"key": "n", "label": "Invoice", "kind": "text"},
                        {"key": "amt", "label": "Amount", "kind": "money"},
                    ],
                    "rows": [{"n": "INV-1", "amt": 100, "amt_label": "$1.00 USD"}],
                },
            },
            {
                "id": "k",
                "type": "kpi",
                "version": 1,
                "payload": {"items": [{"label": "Outstanding", "value": "$1.00 USD"}]},
            },
            {
                "id": "c",
                "type": "chart",
                "version": 1,
                "payload": {
                    "kind": "horizontal_bars",
                    "title": "Aging",
                    "currency": "USD",
                    "total_cents": 100,
                    "total_label": "$1.00 USD",
                    "summary": "Aging summary",
                    "items": [
                        {
                            "label": "Current",
                            "value_cents": 100,
                            "value_label": "$1.00 USD",
                            "pct": 100,
                            "tone": "emerald",
                        }
                    ],
                },
            },
            {"id": "r", "type": "receipt", "version": 1, "payload": {"cost_cents": 0, "elapsed_ms": 0}},
            {"id": "a", "type": "approval", "version": 1, "payload": {"title": "Draft", "summary": "s"}},
            {"id": "x", "type": "pie", "version": 1, "payload": {"summary": "Unknown chart"}},
            {"id": "o", "type": "chart", "version": 99, "payload": {"summary": "Old chart"}},
        ],
    }
    tree = run_js(
        DOM_SHIM
        + """
    const {message} = await ui('views/conversation.js');
    console.log(JSON.stringify(serialize(message(input, null))));
    """,
        item,
    )

    def nodes(node):
        if isinstance(node, dict):
            yield node
            for child in node.get("children", []):
                yield from nodes(child)

    flat = list(nodes(tree))
    tags = {node["tag"] for node in flat}
    types = {node["attrs"].get("data-block-type") for node in flat if "data-block-type" in node.get("attrs", {})}
    fallbacks = {
        node["attrs"].get("data-block-fallback") for node in flat if "data-block-fallback" in node.get("attrs", {})
    }
    assert {"table", "dl", "figure"} <= tags
    # approval is the special draft wrapper, not rendered through the registry; every other block
    # (table, kpi, chart, receipt) must render, and unknown type/version must fall back.
    assert {"table", "kpi", "chart", "receipt"} <= types
    # Both degradation paths are exercised in the real transcript, not just the registry.
    assert "unknown_type" in fallbacks and "unknown_version" in fallbacks


def test_approvals_inbox_route_path_and_merge():
    result = run_js(
        "const {approvalsPath} = await ui('api.js');"
        "const {accountUrl, parse, tabs} = await ui('router.js');"
        "const {mergeActionableApprovals} = await ui('views/approvals.js');"
        "const {approvalStateLabels} = await ui('components/approval.js');"
        "const url = new URL(accountUrl('cus_test', 'approvals'), 'http://localhost');"
        "const merged = mergeActionableApprovals("
        "  [{approval_id: 'a1', state: 'open', created_at_utc: '2031-03-31T14:00:00Z'}],"
        "  [{approval_id: 'a2', state: 'failed', created_at_utc: '2031-03-31T15:00:00Z'},"
        "   {approval_id: 'a1', state: 'failed', created_at_utc: '2031-03-31T14:00:00Z'}]"
        ");"
        "console.log(JSON.stringify(["
        "  tabs.includes('approvals'),"
        "  parse(url),"
        "  approvalsPath('cus_test', {state: 'failed', limit: 25}),"
        "  merged.map(x => [x.approval_id, x.state]),"
        "  approvalStateLabels,"
        "]));",
    )
    assert result == [
        True,
        {"kind": "account", "customer": "cus_test", "tab": "approvals", "invoice": None},
        "/api/customers/cus_test/approvals?state=failed&limit=25",
        [["a2", "failed"], ["a1", "failed"]],
        {
            "open": "Open",
            "executing": "Executing",
            "failed": "Failed",
            "consumed": "Approved",
            "rejected": "Rejected",
            "superseded": "Superseded",
        },
    ]


# --- UX-17: bold and italic may hold code and bold ----------------------------------------------
def test_markdown_parses_nested_inline_code_and_bold():
    tokens = run_js(
        "const {inlineTokens} = await ui('components/markdown.js');"
        "console.log(JSON.stringify(input.map(t => inlineTokens(t))));",
        ["Send via **Email (`$0.01`)** now", "_6 touches before `2031-03-31` are **simulated**_", "**plain**"],
    )
    strong = tokens[0][1]
    assert strong["type"] == "strong" and {"type": "code", "text": "$0.01"} in strong["children"]
    em = tokens[1][0]
    assert em["type"] == "em" and {"type": "code", "text": "2031-03-31"} in em["children"]
    assert {"type": "strong", "text": "simulated"} in em["children"]
    assert tokens[2] == [{"type": "strong", "text": "plain"}]  # no children when there is nothing nested


# --- UX-09: live regions announce counts; the transcript only appends -----------------------------
def test_live_regions_announce_counts_and_new_turns_only():
    got = run_js(
        "const {countLabel} = await ui('components/sidebar.js');"
        "const {turnKeys, sameStart} = await ui('views/conversation.js');"
        "const a = turnKeys([{role: 'user', content: 'hi'}]);"
        "const b = turnKeys([{role: 'user', content: 'hi', message_id: 7}, {role: 'assistant', content: 'yo'}]);"
        "console.log(JSON.stringify([countLabel(1, 'account'), countLabel(200, 'account'),"
        " sameStart(a, b), sameStart(b, a), sameStart([], b)]));",
    )
    assert got == ["1 account shown", "200 accounts shown", True, False, True]
    sidebar = (UI_JS / "components" / "sidebar.js").read_text()
    assert 'class: "rail-scroll", "aria-live"' not in sidebar and 'role: "status", "aria-live": "polite"' in sidebar


# --- UX-18: one name for built-in reminders; no internal conversation id on the card -------------
def test_one_reminder_name_and_no_conversation_id_on_the_card():
    names = run_js(
        "const {mechanismLabel} = await ui('format.js');"
        "console.log(JSON.stringify(['invoice_reminder', 'outbound_call', 'email'].map(mechanismLabel)));",
    )
    assert names == ["Built-in reminder email", "Call", "Email"]
    card = (UI_JS / "components" / "approval.js").read_text()
    assert "Conversation ${conversation}" not in card


# --- UX-18 / UX-20: the System modal names things and counts right --------------------------------
def test_system_modal_rows_name_mechanisms_accounts_and_counts():
    got = run_js(
        "const {spendRows, budgetEntryRows} = await ui('components/system.js');"
        "console.log(JSON.stringify([spendRows(input.by), budgetEntryRows(input.entries, input.names)]));",
        {
            "by": {"email": {"spent_cents": 1, "count": 1}, "outbound_call": {"spent_cents": 400, "count": 2}},
            "entries": [
                {
                    "created_at_utc": "2031-03-31T14:00:00Z",
                    "mechanism": "email",
                    "customer_id": "cus_iufrdrca",
                    "cost_cents": 1,
                },
                {
                    "created_at_utc": "2031-03-31T15:00:00Z",
                    "mechanism": "altpay_model",
                    "customer_id": None,
                    "cost_cents": 50,
                },
            ],
            "names": {"cus_iufrdrca": "Brindlecove Dental"},
        },
        tz="America/Denver",
    )
    spend, entries = got
    assert spend == [["Email", "$0.01 USD · 1 entry"], ["Call", "$4.00 USD · 2 entries"]]
    assert entries[0] == ["Mon 31 Mar 2031 08:00 MDT", "Email", "Brindlecove Dental", "$0.01 USD"]
    assert entries[1][1:3] == ["Model time", "—"]
    assert not any("cus_" in cell or "UTC" in cell for row in entries for cell in row)


def test_css_keeps_the_top_bar_and_panels_from_wrapping_or_spreading():
    css = (UI_JS.parent / "css" / "tokens.css").read_text()
    assert "#topbar .button, #topbar > button, #topbar .chip { white-space: nowrap; flex-shrink: 0; }" in css  # UX-19
    tablet = css.split("@media (max-width: 1024px) {", 1)[1].split("@media", 1)[0]
    assert ".bar-outstanding { display: none; }" in tablet  # up to 1024 px the secondary figure goes
    assert ".data-table th { white-space: nowrap; }" in css  # no "Mechanis/m" headers
    # aging rows no longer spread (align-content: start), and the stack never widens a phone (UX-26)
    assert ".stack { display: grid; grid-template-columns: minmax(0, 1fr); gap: 12px; align-content: start; }" in css


# --- UX-21: the Overview KPIs stack on a phone, so "$3,779.06 USD" is never cut to "$3,779.06 U…" -----
def test_overview_kpis_stack_on_a_phone():
    css = (UI_JS.parent / "css" / "tokens.css").read_text()
    phone = css.split("@media (max-width: 640px) {", 1)[1].split("\n}\n", 1)[0]
    rule = next(line for line in phone.splitlines() if line.strip().startswith(".kpis {"))
    assert "grid-template-columns: minmax(0, 1fr)" in rule  # one column below 640 px
    assert "grid-template-columns: repeat(3, minmax(0, 1fr))" in css.split("@media", 1)[0]  # three on desktop
    # At 390 px (16 px gutters, 12 px panel padding, 8 px card padding) a single card leaves ~318 px for the
    # value; the longest KPI the overview shows ("$1,234,567.89 USD" at 13 px, ~8 px per glyph) needs ~136 px.
    assert 390 - 2 * 16 - 2 * 12 - 2 * 8 > len("$1,234,567.89 USD") * 8


# --- UX-22..25: readable history rows and charts, and a way back from /conversations -------------------
def test_history_titles_and_previews_are_clipped_at_a_word_with_an_ellipsis():
    from src.copilot.store.text import clip_words, conversation_title, preview_text

    title = conversation_title("What do they owe right now, and how much of it is overdue?")
    assert title == "What do they owe right now, and how much of it…" and len(title) <= 48
    assert conversation_title("Show the balance and aging breakdown.") == "Show the balance and aging breakdown."
    preview = preview_text("Per AltPay policy " + "switch the active customer with the selector " * 5)
    assert len(preview) <= 160 and preview.endswith("…") and not preview[:-1].endswith(" ")
    assert clip_words("x" * 200, 48) == "x" * 47 + "…"  # one long word: a hard cut, still marked


def test_origin_tab_is_labelled_and_chart_summary_is_for_screen_readers():
    assert run_js(
        "const {originLabel} = await ui('components/history.js');"
        "console.log(JSON.stringify(['approvals', 'invoices', 'payouts'].map(originLabel)));"
    ) == ["From Approvals", "From Invoices", "From Payouts"]
    chart = (UI_JS / "components" / "chart.js").read_text()
    assert 'el("p", {class: "chart-summary sr-only"}, payload.summary)' in chart  # bars + table stay visible


def test_conversation_history_names_the_account_and_links_back():
    main = (UI_JS / "main.js").read_text()
    recent = main.split('if (route.kind === "recent") {', 1)[1].split("history.render(store.get())", 1)[0]
    assert "Recent conversations for ${account.name}." in recent
    assert 'link(`← Back to ${account.name}`, accountUrl(account.customer_id), {class: "button back-link"})' in recent


# --- UX-28: /c/<id>/chat opens a new conversation instead of "Page not found" ---------------------------
def test_bare_chat_url_opens_a_new_conversation():
    routes = run_js(
        "const {parse, chatUrl} = await ui('router.js');"
        "const at = path => parse(new URL(path, 'http://localhost'));"
        "console.log(JSON.stringify([at('/c/cus_test/chat'), at('/c/cus_test/chat?invoice=QL-01702'),"
        " chatUrl('cus_test', null, 'QL-01702')]));"
    )
    assert routes[0] == {"kind": "new-chat", "customer": "cus_test", "invoice": None}
    assert routes[1]["invoice"] == "QL-01702"
    assert routes[2] == "/c/cus_test/chat/new?draft=1&invoice=QL-01702"
    main = (UI_JS / "main.js").read_text()
    assert (
        'if (route.kind === "new-chat") {\n      navigate(chatUrl(route.customer, null, route.invoice), {replace: true, focus});'
        in main
    )


# --- UX-27: policy answers name the rule, never the document's internal heading numbers -----------------
def test_policy_answers_name_the_rule_not_internal_headings(chat_app_factory):
    client = chat_app_factory()
    for question, rule in (
        ("How do I send them a payment link?", "Per AltPay payment-link rules:"),
        ("What does a call cost?", "Per AltPay call rules:"),
        ("Is it ok to send an SMS at 9pm?", "Per AltPay SMS rules:"),
    ):
        answer = client.post("/chat", headers={"X-Customer-Id": "cus_iufrdrca"}, json={"message": question}).json()[
            "answer"
        ]
        assert answer.startswith(rule), (question, answer[:80])
        assert "Mechanism Catalog" not in answer and "“" not in answer.split("\n")[0]
        assert "_Source: CON-002" in answer or "_Source:" in answer


# --- ARCH-36: the renderer is the XSS boundary -------------------------------------------------------
def test_the_ui_has_no_html_injection_sink():
    sinks = ("innerHTML", "outerHTML", "insertAdjacentHTML", "document.write")
    for path in sorted(UI_JS.rglob("*.js")):
        source = path.read_text()
        assert not any(sink in source for sink in sinks), path


# --- UX-30: every /c/<id>/<x> shape lands somewhere useful ------------------------------------------------
def test_every_account_url_shape_routes_somewhere_useful():
    shapes = [
        "/",
        "/conversations",
        "/conversations?customer=cus_test",
        "/c/cus_test",
        "/c/cus_test/",
        *[f"/c/cus_test/{tab}" for tab in ("overview", "invoices", "contacts", "payouts", "activity", "approvals")],
        "/c/cus_test/chat",
        "/c/cus_test/chat/new?draft=1",
        "/c/cus_test/chat/conv_1",
        "/c/cus_test/conversations",
        "/c/cus_test/bogus",
        "/c/cus_test/overview/extra",
        "/c/cus_test/chat/conv_1/extra",
        "/c",
        "/bogus",
        "/conversations/extra",
        "/c/%E0%A4%A",
    ]
    routes = run_js(
        "const {parse} = await ui('router.js');"
        f"console.log(JSON.stringify({shapes!r}.map(path => parse(new URL(path, 'http://localhost')))));"
    )
    got = dict(zip(shapes, routes))
    assert got["/c/cus_test"] == got["/c/cus_test/"] == {"kind": "redirect", "to": "/c/cus_test/overview"}
    assert got["/c/cus_test/conversations"] == {"kind": "redirect", "to": "/conversations?customer=cus_test"}
    assert got["/conversations?customer=cus_test"] == {"kind": "recent", "customer": "cus_test"}
    assert all(got[f"/c/cus_test/{tab}"]["kind"] == "account" for tab in ("overview", "invoices", "approvals"))
    assert got["/c/cus_test/chat"]["kind"] == "new-chat" and got["/c/cus_test/chat/conv_1"]["kind"] == "chat"
    for unknown in ("/c/cus_test/bogus", "/c/cus_test/overview/extra", "/c/cus_test/chat/conv_1/extra"):
        assert got[unknown] == {"kind": "missing", "customer": "cus_test"}, unknown  # names the account
    for unknown in ("/c", "/bogus", "/conversations/extra", "/c/%E0%A4%A"):
        assert got[unknown] == {"kind": "missing"}, unknown
    assert {route["kind"] for route in routes} == {
        "home",
        "recent",
        "redirect",
        "account",
        "new-chat",
        "chat",
        "missing",
    }
    main = (UI_JS / "main.js").read_text()
    assert 'if (route.kind === "redirect") {\n      navigate(route.to, {replace: true, focus});' in main
    missing = main.split('if (route.kind === "missing") {', 1)[1].split('if (route.kind === "account")', 1)[0]
    assert "There is no such page for ${account.name}." in missing
    assert 'link(`← Back to ${account.name}`, accountUrl(account.customer_id), {class: "button back-link"})' in missing


def test_the_server_serves_the_shell_for_every_account_url_the_router_redirects(chat_app_factory):
    client = chat_app_factory()
    for path in ("/c/cus_iufrdrca", "/c/cus_iufrdrca/conversations", "/c/cus_iufrdrca/bogus"):
        response = client.get(path)
        assert response.status_code == 200 and '<script type="module"' in response.text, path


# --- GOV-003 §5.3 / GOV-004 §3.1: Behavioral DOM verification (replacing source-grep & manual smoke) ----
def test_workspace_smoke_send_bypass_at_two_touches_is_blocked():
    """Automates the tests/WORKSPACE-SMOKE.md manual HITL edge-case checklist in the Node DOM harness.

    At 2/2 manual touches this week:
      1. Opening a direct outreach confirmation dialog renders a <dialog open> with a disabled submit button.
      2. Typing 'NO', clicking the disabled submit button, or force-calling form.requestSubmit() executes zero writes.
      3. Typing 'SEND' enables the submit button, and submitting executes the task with confirm_fatigue='complaint'.
    """
    result = run_js(
        DOM_SHIM
        + """
    const {actionsController} = await ui('components/actions.js');
    const calls = [];
    const announced = [];
    const ctrl = actionsController(async () => {}, msg => announced.push(msg));
    const detail = {
      customer: { customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental', currency: 'USD' },
      oltp: {
        current_utc: '2031-03-31T14:00:00Z',
        week_start: '2031-03-31',
        manual_touches_this_week: 2,
        runtime_state: { churned: false, complaints_count: 0 },
        touch_events: [],
        scheduled_messages: [],
      }
    };
    ctrl.confirm(detail, {
      title: 'Send email · Nerys Umber',
      cost: '$0.01 USD',
      touch: true,
      run: async level => { calls.push(level); return { ok: true }; },
      success: () => 'Email sent',
    });
    const dlg = document.querySelector('dialog[open]');
    const form = dlg.querySelector('form');
    const input = dlg.querySelector('input');
    const buttons = dlg.querySelectorAll('button');
    const submit = buttons.find(b => b.attrs.type === 'submit');

    const initialDisabled = submit.disabled;
    // Step 1: Enter "NO", click disabled control, and force-submit form.requestSubmit()
    input.input('NO');
    const disabledAfterNo = submit.disabled;
    submit.click();
    form.requestSubmit();
    const callsAfterBypassAttempt = calls.length;

    // Step 2: Type "SEND" -> button enables -> submit runs
    input.input('send');
    const disabledAfterSend = submit.disabled;
    form.requestSubmit();
    await new Promise(r => setTimeout(r, 10));

    console.log(JSON.stringify({
      dialogOpenInitially: Boolean(dlg),
      dialogText: dlg.textContent,
      initialDisabled,
      disabledAfterNo,
      callsAfterBypassAttempt,
      disabledAfterSend,
      callsAfterValidSend: calls,
      dialogOpenAfterSuccess: dlg.open,
      announced,
    }));
    """
    )
    assert result["dialogOpenInitially"] is True
    assert "Manual touches this week: 2/2." in result["dialogText"]
    assert "Type SEND to proceed." in result["dialogText"]
    assert result["initialDisabled"] is True
    assert result["disabledAfterNo"] is True
    assert result["callsAfterBypassAttempt"] == 0
    assert result["disabledAfterSend"] is False
    assert result["callsAfterValidSend"] == ["complaint"]
    assert result["dialogOpenAfterSuccess"] is False
    assert result["announced"] == ["Email sent"]


def test_copilot_approval_card_behavioral_send_gate_and_budget_block():
    """Behavioral replacement for test_g3_10_copilot_approve_requires_typed_send_in_ui."""
    result = run_js(
        DOM_SHIM
        + """
    const {approvalCard, approvalHistory} = await ui('components/approval.js');
    const sent = [];
    const detail = {
      customer: { customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental' },
      oltp: { manual_touches_this_week: 2, budget: { remaining_cents: 50000 } }
    };
    const pending = {
      approval_id: 'apr_123456',
      state: 'open',
      title: 'Send Payment Link Reminder',
      summary: 'Email Nerys Umber about QL-01702',
      cost_cents: 1,
      requires_typed_confirmation: true,
      params: { route: 'email' },
      warnings: ['Retention Warning: 3rd touch this week will generate a complaint.']
    };
    const card = approvalCard(pending, detail, 'conv_1', (decision, id) => sent.push([decision, id]), false);
    const input = card.querySelector('input');
    const buttons = card.querySelectorAll('button');
    const approveBtn = buttons.find(b => b.textContent.includes('Approve'));
    const rejectBtn = buttons.find(b => b.textContent === 'Reject');

    const startsDisabled = approveBtn.disabled;
    approveBtn.click();
    input.input('NO');
    const disabledOnNo = approveBtn.disabled;
    approveBtn.click();
    const sentAfterBypass = sent.length;

    input.input('SEND');
    const disabledOnSend = approveBtn.disabled;
    approveBtn.click();

    // Budget-blocked card
    const brokeDetail = { ...detail, oltp: { ...detail.oltp, budget: { remaining_cents: 0 } } };
    const brokeCard = approvalCard({ ...pending, requires_typed_confirmation: false, cost_cents: 5 }, brokeDetail, 'conv_1', () => {}, false);
    const brokeApprove = brokeCard.querySelectorAll('button').find(b => b.textContent.includes('Approve'));

    // Past approvals history renders human labels ("Approved") without raw approval_id or "Claimed for execution"
    const hist = approvalHistory([
      { approval_id: 'apr_secret999', state: 'consumed', created_at_utc: '2031-03-31T14:00:00Z', title: 'Email reminder' }
    ]);

    console.log(JSON.stringify({
      cardText: card.textContent,
      startsDisabled,
      disabledOnNo,
      sentAfterBypass,
      disabledOnSend,
      sentAfterSend: sent,
      rejectDisabled: rejectBtn.disabled,
      brokeDisabled: brokeApprove.disabled,
      brokeText: brokeCard.textContent,
      histText: hist.textContent,
    }));
    """
    )
    assert result["startsDisabled"] is True
    assert result["disabledOnNo"] is True
    assert result["sentAfterBypass"] == 0
    assert result["disabledOnSend"] is False
    assert result["sentAfterSend"] == [["SEND", "apr_123456"]]
    assert "Counts as manual touch 3 this week (limit 2) · cannot be undone once sent" in result["cardText"]
    assert "conv_1" not in result["cardText"]
    assert "apr_123456" not in result["cardText"]
    assert result["brokeDisabled"] is True
    assert "Insufficient weekly budget to approve." in result["brokeText"]
    assert "Approved" in result["histText"]
    assert "apr_secret999" not in result["histText"]
    assert "Claimed for execution" not in result["histText"]


def test_views_and_dialogs_mount_accessible_dom_without_internal_ids():
    """Behavioral DOM verification for conversation, dialog, overview, payouts, activity, and sidebar."""
    result = run_js(
        DOM_SHIM
        + """
    const {conversation} = await ui('views/conversation.js');
    const {dialog} = await ui('components/dialog.js');
    const {overview} = await ui('views/overview.js');
    const {payouts} = await ui('views/payouts.js');
    const {activity} = await ui('views/activity.js');
    const {sidebar} = await ui('components/sidebar.js');

    const detail = {
      as_of_date: '2031-03-31',
      clock: { current_utc: '2031-03-31T14:00:00Z' },
      effective_outstanding_cents: 377906,
      effective_overdue_cents: 317221,
      customer: {
        customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental', currency: 'USD',
        settled_net_last_30_days_cents: 149873
      },
      oldest_overdue_invoice: {
        invoice_id: 'inv_2kn84akbaa', number: 'QL-01702', days_past_due: 45,
        effective_outstanding_cents: 189381
      },
      invoices: [
        { invoice_id: 'inv_2kn84akbaa', number: 'QL-01702', effective_is_overdue: true,
          aging_bucket: '31-60', effective_outstanding_cents: 189381 }
      ],
      settlements: [
        { payment_id: 'pay_secret1', payout_id: 'po_secret2', invoice_number: 'QL-01500',
          paid_at: '2031-03-10', payout_date: '2031-03-12', is_settled_in_bank: true,
          gross_payment_cents: 100000, fee_cents: 2900, fee_adjustment_cents: 0,
          refund_cents: 0, chargeback_cents: 0, net_settled_cents: 97100 }
      ],
      oltp: {
        current_utc: '2031-03-31T14:00:00Z',
        manual_touches_this_week: 0,
        budget: { remaining_cents: 50000 },
        runtime_state: { churned: false, complaints_count: 0 },
        touch_events: [
          { touch_id: 'tch_secret3', mechanism: 'invoice_reminder', status: 'delivered',
            outcome: 'ignored', cost_cents: 1, is_historical: 1,
            occurred_at_utc: '2031-03-29T14:00:00Z', summary: 'Reminder sent' }
        ],
        payment_links: [{ link_id: 'lnk_secret4', amount_cents: 189381, currency: 'USD', status: 'active' }],
        payment_plans: [],
        scheduled_messages: [],
        autopay_offers: [],
      }
    };

    const convNode = conversation(detail, { customer: 'cus_iufrdrca', conversation: 'conv_1', draft: true }, {
      draft: () => '', saveDraft: () => {}, isCurrent: () => true, onMeta: () => {},
      navigate: () => {}, refreshSummaries: () => {}, refreshConversationContext: async () => detail,
    });
    const scrollContainer = convNode.querySelector('.chat-scroll');
    const transcript = convNode.querySelector('.transcript');
    const textarea = convNode.querySelector('textarea');

    // Dialog focus trap & modal behavior
    const dlg = dialog('Confirm test');
    const b1 = document.createElement('button');
    const b2 = document.createElement('button');
    dlg.content.append(b1, b2);
    dlg.show();
    b2.focus();
    const tabPrevented = !dlg.node.dispatchEvent({ type: 'keydown', key: 'Tab', shiftKey: false });
    const focusedAfterTab = document.activeElement === dlg.node.querySelector('button');
    dlg.node.close();

    const ovNode = overview(detail);
    const payNode = payouts(detail);
    const actNode = activity(detail);

    let subFn;
    const fakeStore = {
      get: () => ({
        customers: [{
          customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental', currency: 'USD',
          effective_overdue_cents: 317221, effective_outstanding_cents: 377906,
          effective_max_days_past_due: 95, churned: false, complaints_count: 0,
        }],
        customersError: null,
        route: { kind: 'account', customer: 'cus_iufrdrca' },
        fx: { USD_CAD: 1.37 },
        history: { items: [], loading: false, error: null },
        clock: '2031-03-31T14:00:00Z',
      }),
      subscribe: fn => { subFn = fn; },
    };
    const side = sidebar(fakeStore, {
      openSystem: () => {}, refresh: () => {}, onNew: () => {},
      historyActions: { search: () => {}, toggleArchived: () => {}, loadMore: () => {}, rename: () => {}, archive: () => {} },
    });

    console.log(JSON.stringify({
      textareaLabel: textarea?.attrs['aria-label'],
      transcriptRole: transcript?.attrs.role,
      transcriptLive: transcript?.attrs['aria-live'],
      scrollHasLive: Boolean(scrollContainer?.attrs['aria-live']),
      dialogRoleTag: dlg.node.tag,
      dialogLabelledBy: dlg.node.attrs['aria-labelledby'],
      tabPrevented,
      focusedAfterTab,
      ovKpisCount: ovNode.querySelectorAll('.kpi').length,
      ovText: ovNode.textContent,
      payText: payNode.textContent,
      actText: actNode.textContent,
      sideText: side.root.textContent,
    }));
    """
    )
    assert result["textareaLabel"] == "Message Copilot"
    assert result["transcriptRole"] == "log"
    assert result["transcriptLive"] == "polite"
    assert result["scrollHasLive"] is False
    assert result["dialogRoleTag"] == "dialog"
    assert result["dialogLabelledBy"].startswith("dialog-")
    assert result["tabPrevented"] is True
    assert result["focusedAfterTab"] is True
    assert result["ovKpisCount"] == 3
    assert "Outstanding" in result["ovText"] and "Net settled · 30d" in result["ovText"]
    assert "pay_secret1" not in result["payText"] and "po_secret2" not in result["payText"]
    assert "QL-01500" in result["payText"]
    assert "lnk_secret4" not in result["actText"] and "tch_secret3" not in result["actText"]
    assert "no reply" in result["actText"]
    assert "Days late" in result["sideText"] and "Overdue $" in result["sideText"] and "90+ days" in result["sideText"]
    assert "Healthy" not in result["sideText"]
    assert "$3,172.21 USD" in result["sideText"]


def test_preview_draft_it_and_clarify_chips_send_their_canonical_message():
    """Round 11b (A4): a preview carries "Draft it", a low-confidence turn "X or Y?" chips. On the latest answer
    they are buttons that send the canonical phrase; on an older answer they are inert text; a block never carries
    an endpoint."""

    def item(items):
        return {
            "role": "assistant",
            "content": "a",
            "created_at_utc": None,
            "message_id": 7,
            "actions_json": "[]",
            "model_cost_cents": 0,
            "elapsed_ms": 0,
            "schema": "blocks/1",
            "blocks": [
                {"id": "t", "type": "text", "version": 1, "payload": {"text": "If you ask me to, I'd draft…"}},
                {"id": "s", "type": "suggestions", "version": 1, "payload": {"items": items}},
                {"id": "r", "type": "receipt", "version": 1, "payload": {"cost_cents": 0, "elapsed_ms": 0}},
            ],
        }

    preview = item([{"label": "Draft it", "message": "Send them a reminder for QL-01702"}])
    chips = item(
        [
            {"label": "Reminder", "message": "Send them a reminder"},
            {"label": "Payment link", "message": "Send them a payment link"},
        ]
    )
    out = run_js(
        DOM_SHIM
        + """
    const {message} = await ui('views/conversation.js');
    const sent = [];
    const find = (node, pred) => !node || typeof node !== 'object' ? [] :
      [...(pred(node) ? [node] : []), ...(node.children ?? []).flatMap(c => find(c, pred))];
    const latest = message(input.preview, null, text => sent.push(text));
    const buttons = find(latest, n => n.tag === 'button' && n.attrs['data-suggestion']);
    buttons.forEach(b => b.click());
    const chipNode = message(input.chips, null, text => sent.push(text));
    const chipButtons = find(chipNode, n => n.tag === 'button' && n.attrs['data-suggestion']);
    chipButtons[1].click();
    const older = message(input.preview, null, undefined);
    const inert = find(older, n => n.attrs?.['data-block-type'] === 'suggestions');
    console.log(JSON.stringify({labels: buttons.map(b => b.children.join('')), chipLabels: chipButtons.map(b => b.children.join('')),
      sent, olderButtons: find(older, n => n.tag === 'button').length,
      inert: inert.map(n => serialize(n).children.join(''))}));
    """,
        {"preview": preview, "chips": chips},
    )
    assert out["labels"] == ["Draft it"] and out["chipLabels"] == ["Reminder", "Payment link"]
    assert out["sent"] == ["Send them a reminder for QL-01702", "Send them a payment link"]
    assert out["olderButtons"] == 0 and out["inert"] == ["Suggested: Draft it"]


def test_a_preview_turn_over_http_offers_draft_it_and_the_button_drafts(chat_app_factory):
    """ "Can we send them a reminder?" -> preview (nothing drafted, $0) with "Draft it" -> its message drafts the
    reminder -> Approve runs it once."""
    client = chat_app_factory()
    hdrs = {"X-Customer-Id": "cus_iufrdrca"}
    body = client.post(
        "/chat", headers=hdrs, json={"message": "Can we send them a reminder?", "conversation_id": "prev"}
    ).json()
    assert body["turn_plan"]["mode"] == "preview" and body["pending_approval"] is None and body["actions"] == []
    assert body["model_cost_cents"] == 0 and client.get("/altpay/budget").json()["spent_cents"] == 0
    [draft_it] = body["suggestions"]
    assert draft_it["label"] == "Draft it" and "QL-01702" in draft_it["message"]
    assert {"type": "suggestions"}.items() <= next(b for b in body["blocks"] if b["type"] == "suggestions").items()
    drafted = client.post(
        "/chat", headers=hdrs, json={"message": draft_it["message"], "conversation_id": "prev"}
    ).json()
    assert (
        drafted["turn_plan"]["mode"] == "draft" and drafted["pending_approval"]["tool"] == "send_payment_link_reminder"
    )
    done = client.post(
        "/chat",
        headers=hdrs,
        json={
            "message": "Approve",
            "conversation_id": "prev",
            "approval_id": drafted["pending_approval"]["approval_id"],
        },
    ).json()
    assert [a["tool"] for a in done["actions"]] == ["create_payment_link", "send_email"]
    assert client.get("/altpay/budget").json()["spent_cents"] == 1


# --- Act 3 (W3.2): promoted UX invariants as permanent behavioural DOM checks -------------------
FIND_JS = """
const find = (node, pred) => !node || typeof node !== 'object' ? [] :
  [...(pred(node) ? [node] : []), ...(node.children ?? []).flatMap(c => find(c, pred))];
"""


def test_overview_recommended_step_and_proportional_aging_chart():
    """Overview: one recommended step box, and an aging chart that is *proportional* and multi-tone.

    A zero bucket keeps its legend row but contributes no bar part, each surviving part carries the
    bucket's tone and a width proportional to its cents, and the legend repeats every amount in text
    (never colour alone)."""
    detail = {
        "as_of_date": "2031-03-31",
        "clock": {"current_utc": "2031-03-31T14:00:00Z"},
        "effective_outstanding_cents": 300000,
        "effective_overdue_cents": 300000,
        "customer": {
            "customer_id": "cus_iufrdrca",
            "name": "Brindlecove Dental",
            "currency": "USD",
            "settled_net_last_30_days_cents": 149873,
            "open_invoice_count": 4,
            "overdue_invoice_count": 4,
        },
        "oldest_overdue_invoice": {
            "invoice_id": "inv_hidden",
            "number": "QL-01702",
            "days_past_due": 45,
            "effective_outstanding_cents": 200000,
        },
        "invoices": [
            {"number": "QL-1", "effective_is_overdue": True, "aging_bucket": "1-30", "effective_outstanding_cents": 0},
            {
                "number": "QL-2",
                "effective_is_overdue": True,
                "aging_bucket": "31-60",
                "effective_outstanding_cents": 200000,
            },
            {
                "number": "QL-3",
                "effective_is_overdue": True,
                "aging_bucket": "61-90",
                "effective_outstanding_cents": 100000,
            },
            {"number": "QL-4", "effective_is_overdue": True, "aging_bucket": "90+", "effective_outstanding_cents": 0},
        ],
        "contacts": [{"name": "Nerys Umber", "email_valid": True}],
        "oltp": {
            "runtime_state": {"churned": False},
            "touch_events": [],
            "budget": {"remaining_cents": 50000},
            "manual_touches_this_week": 0,
        },
    }
    result = run_js(
        DOM_SHIM
        + FIND_JS
        + """
    const {overview} = await ui('views/overview.js');
    const view = overview(input);
    const one = ui => find(view, n => n.attrs?.['data-ui'] === ui);
    const bar = one('seg-bar')[0];
    const parts = find(bar, n => n.attrs?.['data-ui'] === 'seg-part');
    const legend = one('seg-legend')[0];
    console.log(JSON.stringify({
      step: one('step-box').length,
      stepText: one('step-box')[0]?.textContent,
      barRole: bar?.attrs.role,
      barLabel: bar?.attrs['aria-label'],
      barStyle: bar?.attrs.style,
      parts: parts.map(p => [p.attrs['data-tone'], p.attrs.style, p.attrs.title]),
      legendItems: find(legend, n => n.attrs?.['data-ui'] === 'seg-item').length,
      legendDots: find(legend, n => n.attrs?.['data-ui'] === 'seg-dot').map(d => d.attrs['data-tone']),
      legendText: legend?.textContent,
      kpis: find(view, n => n.attrs?.class === 'kpi').length,
    }));
    """,
        detail,
    )
    assert result["step"] == 1
    assert "Recommended step" in result["stepText"]
    assert result["barRole"] == "img" and result["barLabel"] == "Overdue balance by aging bucket"
    assert "display:flex" in result["barStyle"] and "overflow:hidden" in result["barStyle"]
    # Zero buckets contribute no part; the two funded buckets keep their own tone and width.
    assert result["parts"] == [
        ["warning", "flex:200000 1 0", "31–60 days: $2,000.00 USD (67%)"],
        ["bad", "flex:100000 1 0", "61–90 days: $1,000.00 USD (33%)"],
    ]
    # The legend still names every bucket, including the empty ones, as text. An empty bucket keeps a
    # neutral dot: a red dot beside "$0.00 USD" would claim a severity the account does not have.
    assert result["legendItems"] == 4
    assert result["legendDots"] == ["muted", "warning", "bad", "muted"]
    assert "$2,000.00 USD (67%)" in result["legendText"]
    assert "$0.00 USD (0%)" in result["legendText"]
    assert result["kpis"] == 3


def _conversation_harness() -> str:
    """A conversation instance whose POST /chat and history GET are gated so the optimistic echo can
    be observed mid-flight, then resolved as success, server error or AbortError."""
    return """
    const detail = {
      customer: { customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental', currency: 'USD' },
      invoices: [{ number: 'QL-01702' }],
      oltp: { manual_touches_this_week: 0, budget: { remaining_cents: 50000 }, runtime_state: {} },
    };
    const route = { customer: 'cus_iufrdrca', conversation: 'conv_1', draft: false, invoice: null, tab: 'overview' };
    const initial = {
      title: 'Conversation', archived: false, has_more_before: false, approvals: [], pending_approval: null,
      messages: [
        { message_id: 1, role: 'user', content: 'hi', actions_json: '[]', created_at_utc: null },
        { message_id: 2, role: 'assistant', content: 'hello', actions_json: '[]', created_at_utc: null,
          schema: 'blocks/1', blocks: [{ id: 't', type: 'text', version: 1, payload: { text: 'hello' } }] },
      ],
    };
    const answer = {
      conversation_id: 'conv_1', answer: 'Answer text', actions: [], schema: 'blocks/1',
      blocks: [{ id: 't', type: 'text', version: 1, payload: { text: 'Answer text' } }],
      model_cost_cents: 1, elapsed_ms: 5,
    };
    const history = { ...initial, messages: [...initial.messages,
      { message_id: 3, role: 'user', content: 'Send a reminder', actions_json: '[]', created_at_utc: null },
      { message_id: 4, role: 'assistant', content: 'Answer text', actions_json: '[]', created_at_utc: null,
        schema: 'blocks/1', blocks: [{ id: 't', type: 'text', version: 1, payload: { text: 'Answer text' } }] }] };
    let serial = 0;
    global.window = { crypto: { randomUUID: () => `req-${++serial}` } };
    const build = mode => {
      let release;
      const gate = new Promise(resolve => { release = resolve; });
      global.fetch = async path => {
        if (String(path) !== '/chat') {
          return { ok: true, status: 200, headers: { get: () => null }, json: async () => history };
        }
        await gate;
        if (mode === 'error') {
          return { ok: false, status: 500, headers: { get: () => null }, json: async () => ({ detail: 'Boom from server' }) };
        }
        if (mode === 'abort') {
          const error = new Error('aborted');
          error.name = 'AbortError';
          throw error;
        }
        return { ok: true, status: 200, headers: { get: () => null }, json: async () => answer };
      };
      const conv = conversation(detail, route, {
        initialHistory: { snapshot: initial }, isCurrent: () => true, navigate: () => {}, announce: () => {},
        refreshSummaries: () => {}, refreshConversationContext: async () => detail, onMeta: () => {},
        draft: () => '', saveDraft: () => {}, historyActions: {},
      });
      return { conv, form: conv.querySelector('.composer'), textarea: conv.querySelector('textarea'), release };
    };
    const echo = conv => ({
      optimistic: find(conv, n => n.attrs?.['data-ui'] === 'optimistic'),
      pills: find(conv, n => n.attrs?.['data-ui'] === 'typing-pill'),
    });
    const snapshot = mode => {
      const { conv: mounted, form, textarea, release } = build(mode);
      textarea.input('Send a reminder');
      const submitEnabled = !form.querySelectorAll('button').find(b => b.attrs.type === 'submit').disabled;
      form.requestSubmit();
      const during = echo(mounted);
      const result = {
        submitEnabled,
        duringOptimistic: during.optimistic.map(n => [n.attrs['data-role'], n.attrs['aria-hidden'], n.textContent]),
        duringPills: during.pills.map(n => [n.attrs['data-role'], n.attrs['aria-label'] ?? null]),
        badges: during.pills.flatMap(n => find(n, c => c.attrs?.['data-ui'] === 'assistant-badge').map(b => b.textContent)),
      };
      return { ...result, mounted, release };
    };
    """


def test_conversation_optimistic_turn_and_typing_pill_are_cleaned_up_on_success_error_and_abort():
    """The user's turn and a "Thinking…" pill appear before POST /chat resolves, marked optimistic.
    Every exit path (success, server error, cancelled send) clears them; only stored turns remain."""
    result = run_js(
        DOM_SHIM
        + FIND_JS
        + _conversation_harness()
        + """
    const { conversation } = await ui('views/conversation.js');
    const ok = snapshot('ok');
    const during = {
      submitEnabled: ok.submitEnabled, optimistic: ok.duringOptimistic, pills: ok.duringPills, badges: ok.badges,
    };
    ok.release();
    await new Promise(r => setTimeout(r, 30));
    const afterOk = echo(ok.mounted);
    const stored = find(ok.mounted, n => n.attrs?.['data-role'] === 'user' && n.attrs?.['data-ui'] === undefined)
      .map(n => n.textContent);

    const failure = snapshot('error');
    failure.release();
    await new Promise(r => setTimeout(r, 30));
    const afterError = echo(failure.mounted);
    const alerts = find(failure.mounted, n => n.attrs?.role === 'alert').map(n => n.textContent);

    const abort = snapshot('abort');
    abort.release();
    await new Promise(r => setTimeout(r, 30));
    const afterAbort = echo(abort.mounted);

    const noInvoice = conversation(detail, { ...route, invoice: null }, {
      initialHistory: { snapshot: initial }, isCurrent: () => true, navigate: () => {}, announce: () => {},
      refreshSummaries: () => {}, refreshConversationContext: async () => detail, onMeta: () => {},
      draft: () => '', saveDraft: () => {}, historyActions: {},
    });
    const withInvoice = conversation(detail, { ...route, invoice: 'QL-01702' }, {
      initialHistory: { snapshot: initial }, isCurrent: () => true, navigate: () => {}, announce: () => {},
      refreshSummaries: () => {}, refreshConversationContext: async () => detail, onMeta: () => {},
      draft: () => '', saveDraft: () => {}, historyActions: {},
    });
    const meta = find(withInvoice, n => n.attrs?.['data-ui'] === 'composer-meta').map(n => n.textContent);
    console.log(JSON.stringify({
      during,
      afterOk: [afterOk.optimistic.length, afterOk.pills.length, stored],
      afterError: [afterError.optimistic.length, afterError.pills.length, alerts],
      afterAbort: [afterAbort.optimistic.length, afterAbort.pills.length],
      meta,
      metaNoInvoice: find(noInvoice, n => n.attrs?.['data-ui'] === 'composer-meta').map(n => n.textContent),
      clearLink: find(withInvoice, n => n.attrs?.['aria-label'] === 'Remove invoice QL-01702 from this message').length,
      roles: find(ok.mounted, n => n.attrs?.['data-role']).map(n => n.attrs['data-role']),
    }));
    """
    )
    assert result["during"]["submitEnabled"] is True
    assert len(result["during"]["optimistic"]) == 1
    role, hidden, text = result["during"]["optimistic"][0]
    assert role == "user" and hidden == "true" and "Send a reminder" in text
    assert result["during"]["pills"] == [["assistant", None]]
    assert result["during"]["badges"] == ["Q"]
    # Success: the optimistic copies are gone and the stored user/assistant turns carry data-role.
    assert result["afterOk"][0] == 0 and result["afterOk"][1] == 0
    assert any("Send a reminder" in text for text in result["afterOk"][2])
    assert "user" in result["roles"] and "assistant" in result["roles"]
    # Server error: no ghost turn, and the failure panel is announced.
    assert result["afterError"][0] == 0 and result["afterError"][1] == 0
    assert any("Boom from server" in text for text in result["afterError"][2])
    # A cancelled send (route change) leaves nothing behind either.
    assert result["afterAbort"] == [0, 0]
    assert "Enter sends · Shift+Enter newline" in result["meta"][0]
    assert "Invoice QL-01702" in result["meta"][0]
    assert "Enter sends · Shift+Enter newline" in result["metaNoInvoice"][0]
    assert result["clearLink"] == 1


def test_sidebar_status_dots_single_row_footer_tab_counts_and_semantic_notice_close():
    """Sidebar: status dots carry tones, the footer is one row, tab badges count what waits, and the
    toast's dismiss control is a real <button> (Space/Enter need no keydown shim)."""
    result = run_js(
        DOM_SHIM
        + FIND_JS
        + """
    const {sidebar} = await ui('components/sidebar.js');
    const {domainTabs, setTabCounts} = await ui('components/account.js');
    const {noticeClose} = await ui('dom.js');
    const store = {
      get: () => ({
        customers: [
          { customer_id: 'cus_late', name: 'Brindlecove Dental', currency: 'USD',
            effective_overdue_cents: 317221, effective_outstanding_cents: 377906,
            effective_max_days_past_due: 95, churned: false, complaints_count: 0 },
          { customer_id: 'cus_paid', name: 'Northpeak Rail Ltd', currency: 'USD',
            effective_overdue_cents: 0, effective_outstanding_cents: 0,
            effective_max_days_past_due: 0, churned: false, complaints_count: 0 },
        ],
        customersError: null,
        route: { kind: 'account', customer: 'cus_paid' },
        fx: { USD_CAD: 1.37 },
        history: { items: [], loading: false, error: null },
        clock: '2031-03-31T14:00:00Z',
      }),
      subscribe: () => {},
    };
    const side = sidebar(store, {
      openSystem: () => {}, refresh: () => {}, onNew: () => {},
      historyActions: { filter: () => {}, load: () => {}, currentCustomer: () => 'cus_paid', updateMeta: async () => {}, announce: () => {} },
    });
    const dots = find(side.root, n => (n.attrs?.class || '').split(/\\s+/).includes('dot'));
    const footer = side.root.querySelector('.sidebar-footer');
    const group = domainTabs({ customer: 'cus_late', tab: 'invoices' }, { invoices: 2 });
    const before = group.querySelector('[data-count="invoices"]');
    const beforeBadge = [before?.textContent, before?.attrs.hidden];
    setTabCounts(group, { invoices: 0, approvals: 3 });
    const invoices = group.querySelector('[data-count="invoices"]');
    const approvals = group.querySelector('[data-count="approvals"]');
    let clicked = 0;
    const close = noticeClose(() => { clicked += 1; });
    close.click();
    console.log(JSON.stringify({
      tones: dots.map(d => d.attrs['data-tone']),
      footerClass: footer?.attrs.class,
      footerChildren: footer?.children.length,
      beforeBadge,
      invoiceBadge: [invoices?.textContent, invoices?.hidden],
      approvalBadge: [approvals?.textContent, approvals?.hidden],
      approvalLabel: group.querySelector('#tab-approvals')?.attrs['aria-label'],
      close: [close.tag, close.attrs.type, close.attrs.class, close.attrs['aria-label'], clicked],
    }));
    """
    )
    # Two worklist dots (90+ days late = bad, paid-up current account = indigo) plus the clock dot.
    assert sorted(result["tones"]) == ["bad", "good", "indigo"]
    assert "sidebar-footer" in result["footerClass"] and "spread" in result["footerClass"]
    assert result["footerChildren"] == 2  # clock row + System: one row, never wrapped
    assert result["beforeBadge"] == ["2", None]
    assert result["invoiceBadge"] == ["", True]  # a zero count hides its badge, never "0"
    assert result["approvalBadge"] == ["3", False]
    assert result["approvalLabel"] == "Approvals, 3 pending"
    assert result["close"] == ["button", "button", "notice-close", "Dismiss notification", 1]


# --- Act 3 (W3.V): two open drafts for one invoice are flagged in the approvals inbox -------------
def test_approvals_inbox_warns_on_duplicate_open_drafts():
    """Two open drafts for the same invoice are a trap: approving one leaves a stale twin. The inbox
    marks each duplicate card with a note while a lone draft for another invoice stays clean."""
    result = run_js(
        DOM_SHIM
        + """
    const {approvals} = await ui('views/approvals.js');
    global.window = { crypto: { randomUUID: () => 'req-1' } };
    const draft = (approval_id, invoice_number, hour) => ({
      approval_id, state: 'open', invoice_number, title: 'Create Payment Link & Send Reminder',
      summary: 'Email Nerys Umber', conversation_id: `conv_${approval_id}`, conversation_title: 'Payment terms',
      created_at_utc: `2031-03-31T${hour}:00:00Z`, cost_cents: 1, attempt_count: 0,
    });
    const items = [draft('apr_a', 'QL-01702', '14'), draft('apr_b', 'QL-01702', '15'), draft('apr_c', 'QL-01500', '13')];
    global.fetch = async path => ({
      ok: true, status: 200, headers: { get: () => null },
      json: async () => ({ approvals: String(path).includes('state=failed') ? [] : items }),
    });
    const detail = { customer: { customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental', currency: 'USD' } };
    const view = approvals(detail, {}, { signal: undefined, isCurrent: () => true });
    await new Promise(r => setTimeout(r, 30));
    const find = (node, pred) => !node || typeof node !== 'object' ? [] :
      [...(pred(node) ? [node] : []), ...(node.children ?? []).flatMap(c => find(c, pred))];
    const notes = find(view, n => n.attrs?.role === 'note');
    const cards = find(view, n => n.attrs?.['data-approval-state'] === 'open');
    console.log(JSON.stringify({
      notes: notes.map(n => n.textContent.trim()),
      cards: cards.length,
      notesPerCard: cards.map(card => find(card, n => n.attrs?.role === 'note').length),
    }));
    """
    )
    assert result["cards"] == 3
    assert result["notes"] == ["Another open draft for this invoice is already pending."] * 2
    assert sorted(result["notesPerCard"]) == [0, 1, 1]


# --- Content-parity probes in the browser smoke (behaviour, not source text) -----------------------
def test_missing_visible_text_normalizes_whitespace():
    """A label wrapped across lines still matches; an absent one is reported by its exact name."""
    page_text = "Net settled\n  · 30d   Needs\tattention Quick actions"
    assert smoke.missing_visible_text(page_text, ["Net settled · 30d", "Quick actions"]) == []
    assert smoke.missing_visible_text(page_text, ["Recommended step", "Aging breakdown"]) == [
        "Recommended step",
        "Aging breakdown",
    ]
    # CSS text-transform is presentation only: uppercase legacy labels still match.
    assert (
        smoke.missing_visible_text("NET SETTLED · 30D RECOMMENDED STEP", ["Net settled · 30d", "Recommended step"])
        == []
    )


def test_expected_settled_net_label_comes_from_the_server_figure(monkeypatch):
    """The probe reads computed data from the open detail API and renders it with the shared formatter."""

    class _Response:
        def __init__(self, payload):
            self._payload = payload

        def __enter__(self):
            return self

        def __exit__(self, *args):
            return False

        def read(self):
            return json.dumps(self._payload).encode("utf-8")

    calls = []

    def fake_urlopen(url, timeout=10):
        calls.append(url)
        return _Response({"customer": {"settled_net_last_30_days_cents": 149873, "currency": "USD"}})

    monkeypatch.setattr(smoke.urllib.request, "urlopen", fake_urlopen)
    assert smoke.expected_settled_net_label() == "$1,498.73 USD"
    assert calls and calls[0].endswith("/api/customers/cus_iufrdrca")

    # A different computed figure changes the label: it is never a literal baked into the probe.
    def fake_urlopen_cad(url, timeout=10):
        return _Response({"customer": {"settled_net_last_30_days_cents": 2500, "currency": "CAD"}})

    monkeypatch.setattr(smoke.urllib.request, "urlopen", fake_urlopen_cad)
    assert smoke.expected_settled_net_label() == "$25.00 CAD"


def test_content_parity_passes_for_full_legacy_overview(monkeypatch):
    """Every parity label present (legacy) → no failure and no findings."""
    monkeypatch.setattr(smoke, "FINDINGS", [])
    monkeypatch.setattr(smoke, "js", lambda page, expr: LEGACY_OVERVIEW_TEXT)
    monkeypatch.setattr(smoke, "expected_settled_net_label", lambda: "$1,498.73 USD")

    smoke.check_overview_content_parity("page-1")

    assert smoke.FINDINGS == []


def test_content_parity_fails_and_reports_every_regression_on_web_stub(monkeypatch):
    """The KPI-only web stub drops the decision content and copilot entry → P1 findings + hard failure."""
    monkeypatch.setattr(smoke, "FINDINGS", [])
    monkeypatch.setattr(smoke, "js", lambda page, expr: WEB_STUB_OVERVIEW_TEXT)
    monkeypatch.setattr(smoke, "expected_settled_net_label", lambda: "$1,498.73 USD")

    with pytest.raises(smoke.SmokeFailure):
        smoke.check_overview_content_parity("page-1")

    parity = [f for f in smoke.FINDINGS if f["kind"] == "content-parity"]
    assert all(f["severity"] == "P1" for f in parity)
    assert {f["detail"].split("'")[1] for f in parity} == {
        "Net settled · 30d",
        "Needs attention",
        "Recommended step",
        "Aging breakdown",
        "Recent activity",
        "Quick actions",
        "$1,498.73 USD",
        "Ask Copilot",
    }


def test_content_parity_p2_when_server_figure_unavailable(monkeypatch):
    """A transient API error is a non-blocking P2 finding, not a hard failure of the parity gate."""
    monkeypatch.setattr(smoke, "FINDINGS", [])
    monkeypatch.setattr(smoke, "js", lambda page, expr: LEGACY_OVERVIEW_TEXT)

    def explode():
        raise OSError("temporary API outage")

    monkeypatch.setattr(smoke, "expected_settled_net_label", explode)

    smoke.check_overview_content_parity("page-1")

    assert [f["kind"] for f in smoke.FINDINGS] == ["figure-unavailable"]
    assert smoke.FINDINGS[0]["severity"] == "P2"
